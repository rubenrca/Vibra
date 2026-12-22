//! Visualize content references are meaningful only on their own lines in a
//! Codex answer. Preserve ordinary Markdown, especially examples in code.
use std::{ops::Range, sync::Arc};

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;

const REFERENCE: &str = "\u{e200}visualize\u{e202}";
const DIRECTIVE: &str = "::codex-inline-vis{";
pub const MAX_VISUALS: usize = 4;
pub const MAX_BYTES: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    File(String),
    /// File name relative to the host-supplied work directory of a Codex
    /// terminal thread. Only an authenticated hook event can set this.
    TerminalWork(String),
    /// A Codex completion identified this file in the active pane's
    /// project output directory. Terminal output alone cannot request it.
    TerminalProject(std::path::PathBuf),
    /// The canvas, player and history share one immutable source per draft.
    Inline(Arc<str>),
    /// Only a local file explicitly picked in the native open panel. This
    /// variant is never constructed by parsing a reply or a terminal URL.
    Selected(std::path::PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Visual {
    pub source: Source,
    pub title: String,
    pub wide: bool,
}

#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    Text(&'a str),
    Loading,
    Unavailable,
    Visual(Visual),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Inline,
    Artifact,
}

pub fn request(prompt: &str) -> Option<Request> {
    let mut request = None;
    for word in prompt.split_whitespace() {
        let word = word.trim_end_matches([':', ',', '.', '!', '?']);
        if word.eq_ignore_ascii_case("@artifact") {
            return Some(Request::Artifact);
        }
        if word.eq_ignore_ascii_case("@visualize") || word.eq_ignore_ascii_case("$visualize") {
            request = Some(Request::Inline);
        }
    }
    request
}

/// An untagged follow-up continues an open artifact. An explicit Visualize
/// request stays inline even when the same conversation has a canvas.
pub fn uses_canvas(prompt: &str, canvas_open: bool) -> bool {
    match request(prompt) {
        Some(Request::Artifact) => true,
        Some(Request::Inline) => false,
        None => canvas_open,
    }
}

pub fn possible(text: &str) -> bool {
    text.contains('\u{e200}')
        || text.contains("::codex-")
        || text.contains("```visualize")
        || text.contains("~~~visualize")
}

#[derive(Deserialize)]
struct Reference {
    path: String,
    title: Option<String>,
    mode: Option<String>,
}

pub(crate) fn reference(line: &str) -> Option<Visual> {
    let Reference { path, title, mode } = if let Some(rest) = line.strip_prefix(REFERENCE) {
        let reference: Reference = serde_json::from_str(rest.strip_suffix('\u{e201}')?).ok()?;
        if !reference.path.starts_with('/') {
            return None;
        }
        reference
    } else {
        let attributes = line.strip_prefix(DIRECTIVE)?.strip_suffix('}')?.trim();
        let path = attributes.strip_prefix("file=\"")?.strip_suffix('"')?;
        if path.contains('"') {
            return None;
        }
        Reference {
            path: path.to_owned(),
            title: None,
            mode: None,
        }
    };
    if !path.ends_with(".html") || path.len() > 4096 || path.chars().any(char::is_control) {
        return None;
    }
    let title = title
        .filter(|s| !s.trim().is_empty() && s.len() <= 240 && !s.chars().any(char::is_control))
        .unwrap_or_else(|| "Visualization".into());
    Some(Visual {
        source: Source::File(path),
        title,
        wide: mode.as_deref() == Some("wide"),
    })
}

fn paragraph<'a>(
    source: &'a str,
    range: Range<usize>,
    streaming: bool,
    out: &mut Vec<(Range<usize>, Part<'a>)>,
) {
    let mut start = range.start;
    for piece in source[range].split_inclusive('\n') {
        let bounds = start..start + piece.len();
        start = bounds.end;
        let line = piece.trim();
        if line.is_empty() {
            continue;
        }
        let incoming = streaming && !piece.ends_with('\n') && start == source.len();
        let recognized = line.starts_with(REFERENCE) || line.starts_with(DIRECTIVE);
        let partial = incoming
            && (REFERENCE.starts_with(line)
                || (line.starts_with("::codex-") && DIRECTIVE.starts_with(line)));
        if recognized || partial {
            let part = if incoming {
                Part::Loading
            } else {
                reference(line)
                    .map(Part::Visual)
                    .unwrap_or(Part::Unavailable)
            };
            out.push((bounds, part));
        }
    }
}

fn closed_fence(raw: &str) -> bool {
    let mut lines = raw.lines();
    let opening = lines.next().unwrap_or_default().trim_start();
    let Some(marker) = opening.chars().next() else {
        return false;
    };
    let n = opening.chars().take_while(|&c| c == marker).count();
    let end = lines.next_back().unwrap_or_default().trim();
    n >= 3 && end.len() >= n && end.chars().all(|c| c == marker)
}

/// The direct HTML transport is reserved for a top-level Visualize fence.
/// Never treat HTML, links, quoted directives, or regular code samples as widgets.
pub fn parts(source: &str, streaming: bool) -> Vec<Part<'_>> {
    if !possible(source) {
        return vec![Part::Text(source)];
    }
    let mut matches = Vec::new();
    let mut depth = 0usize;
    let mut fence = None;
    let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_GFM;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    match tag {
                        Tag::Paragraph => paragraph(source, range, streaming, &mut matches),
                        Tag::CodeBlock(CodeBlockKind::Fenced(info))
                            if matches!(info.trim(), "visualize" | "visualize-wide") =>
                        {
                            fence = Some((info.trim() == "visualize-wide", String::new()));
                        }
                        _ => {}
                    }
                }
                depth += 1;
            }
            Event::Text(value) => {
                if let Some((_, text)) = &mut fence {
                    text.push_str(&value);
                }
            }
            Event::End(tag) => {
                depth = depth.saturating_sub(1);
                if tag == TagEnd::CodeBlock
                    && let Some((wide, text)) = fence.take()
                {
                    let part = if streaming {
                        Part::Loading
                    } else if !closed_fence(&source[range.clone()])
                        || text.trim().is_empty()
                        || text.len() > MAX_BYTES
                    {
                        Part::Unavailable
                    } else {
                        Part::Visual(Visual {
                            source: Source::Inline(text.into()),
                            title: "Visualization".into(),
                            wide,
                        })
                    };
                    matches.push((range, part));
                }
            }
            _ => {}
        }
    }
    let mut result = Vec::new();
    let mut cursor = 0;
    for (i, (range, part)) in matches.into_iter().enumerate() {
        let before = &source[cursor..range.start];
        if !before.trim().is_empty() {
            result.push(Part::Text(before));
        }
        cursor = range.end;
        if i < MAX_VISUALS {
            result.push(part);
        } else if i == MAX_VISUALS {
            result.push(Part::Unavailable);
        }
    }
    if !source[cursor..].trim().is_empty() {
        result.push(Part::Text(&source[cursor..]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_codex_reference_formats_keep_surrounding_markdown_and_width() {
        let text = "Before\n\u{e200}visualize\u{e202}{\"path\":\"/private/chart.html\",\"mode\":\"wide\",\"title\":\"Sales\"}\u{e201}\nAfter\n::codex-inline-vis{file=\"stats.html\"}\n";
        let parts = parts(text, false);
        assert!(
            matches!(parts.as_slice(),[Part::Text("Before\n"), Part::Visual(Visual{wide:true,source:Source::File(path),title}),Part::Text("After\n"),Part::Visual(Visual{wide:false,..})] if title=="Sales" && path=="/private/chart.html"),
            "{parts:?}"
        );
    }
    #[test]
    fn fences_do_not_activate_when_quoted_or_shown_as_code() {
        for text in [
            "```html\n<button>Test</button>\n```",
            "```txt\n::codex-inline-vis{file=\"a.html\"}\n```",
            "> ::codex-inline-vis{file=\"a.html\"}",
            "    ::codex-inline-vis{file=\"a.html\"}",
            "- ::codex-inline-vis{file=\"a.html\"}",
            "This is ::codex-inline-vis{file=\"a.html\"}",
            "````md\n```visualize\nLook\n```\n````",
        ] {
            assert_eq!(parts(text, false), vec![Part::Text(text)]);
        }
        assert_eq!(
            parts("::codex-inline-vis{file=\"a", true),
            vec![Part::Loading]
        );
        assert_eq!(
            parts("::codex-inline-vis{file=\"a", false),
            vec![Part::Unavailable]
        );
        assert_eq!(
            parts(
                "\u{e200}visualize\u{e202}{\"path\":\"rel.html\"}\u{e201}",
                false
            ),
            vec![Part::Unavailable]
        );
    }

    #[test]
    fn inline_html_is_held_until_the_turn_completes() {
        for incomplete in [
            "```visualize\n<script>partial",
            "~~~~visualize\n<p>example</p>\n~~~",
        ] {
            assert_eq!(parts(incomplete, false), vec![Part::Unavailable]);
        }
        let text =
            "Intro\n\n```visualize-wide\n<input type=\"range\"><script>1</script>\n```\n\nEnd";
        assert!(matches!(
            parts(text, true).as_slice(),
            [Part::Text(_), Part::Loading, Part::Text(_)]
        ));
        let parsed = parts(text, false);
        assert!(
            matches!(parsed.as_slice(),[Part::Text(_),Part::Visual(Visual{wide:true,source:Source::Inline(s),..}),Part::Text(_)] if s.as_ref()=="<input type=\"range\"><script>1</script>\n"),
            "{parsed:?}"
        );
    }

    #[test]
    fn detection_does_not_treat_addresses_or_quoted_files_as_tags() {
        assert_eq!(request("Show @Visualize: a diagram"), Some(Request::Inline));
        assert_eq!(request("$visualize test"), Some(Request::Inline));
        assert_eq!(request("@Artifact: Lake"), Some(Request::Artifact));
        for prompt in [
            "foo@visualize",
            "@\"visualize\"",
            "@visualizer",
            "$visualize.md",
            "foo@artifact",
            "@\"artifact\"",
            "@artifacts",
        ] {
            assert_eq!(request(prompt), None);
        }
    }

    #[test]
    fn explicit_visual_requests_override_the_current_canvas_state() {
        for open in [false, true] {
            assert_eq!(uses_canvas("Add a sailboat", open), open);
            assert!(!uses_canvas("@Visualize this", open));
            assert!(!uses_canvas("$visualize this", open));
            assert!(uses_canvas("@artifact this", open));
            assert!(uses_canvas("Use $visualize for this @Artifact", open));
        }
    }
}
