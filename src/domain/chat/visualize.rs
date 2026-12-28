//! All providers can return explicit top-level visual fences. Only Codex
//! replies may name a file, and only in the original thread.
pub mod chart;
use super::ChatAgent;
use std::{ops::Range, sync::Arc};

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;

const REFERENCE: &str = "\u{e200}visualize\u{e202}";
const DIRECTIVE: &str = "::codex-inline-vis{";
pub const MAX_VISUALS: usize = 4;
pub const MAX_BOARD_FRAMES: usize = 12;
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
    /// A data-only chart spec.
    Chart(Arc<str>),
    /// Only a local file explicitly picked in the native open panel. This
    /// variant is never constructed by parsing a reply or a terminal URL.
    Selected(std::path::PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Visual {
    pub source: Source,
    pub title: String,
    pub wide: bool,
    pub canvas: bool,
}

impl Source {
    pub fn embedded(&self) -> bool {
        matches!(self, Self::Inline(_) | Self::Chart(_))
    }
}

pub fn valid_title(title: &str) -> bool {
    !title.trim().is_empty()
        && title.len() <= 240
        && !title.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl Visual {
    pub fn embedded(format: &str, title: Option<&str>, body: &str) -> Option<Self> {
        if body.len() > MAX_BYTES || body.trim().is_empty() || body.contains('\0') {
            return None;
        }
        let canvas = format == "vibra-artifact";
        let (source, fallback) = match format {
            "vibra-chart" => {
                let spec = chart::Chart::parse(body)?;
                (Source::Chart(body.into()), spec.title)
            }
            "visualize" | "visualize-wide" | "vibra-artifact" => (
                Source::Inline(body.into()),
                if canvas { "Artifact" } else { "Visualization" }.to_owned(),
            ),
            _ => return None,
        };
        Some(Self {
            source,
            title: title
                .filter(|s| valid_title(s))
                .map(str::to_owned)
                .unwrap_or(fallback),
            wide: canvas || format == "visualize-wide",
            canvas,
        })
    }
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
        || text.contains("```vibra-")
        || text.contains("~~~vibra-")
}

#[derive(Deserialize)]
struct Reference {
    path: String,
    title: Option<String>,
    mode: Option<String>,
}

/// Hooks and viewer links can both name the same fragment. Give their
/// filename fallback the same label without changing explicit titles.
pub(crate) fn generated_title(stem: &str) -> String {
    let mut title = stem
        .strip_prefix("artifact-")
        .unwrap_or(stem)
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() {
        return "Artifact".into();
    }
    if !title.bytes().any(|c| c.is_ascii_uppercase())
        && let Some(first) = title.get_mut(..1)
    {
        first.make_ascii_uppercase();
    }
    title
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
    let stem = path.rsplit('/').next()?.strip_suffix(".html")?;
    let canvas = stem.starts_with("artifact-") || stem == "artifact";
    let title = title
        .filter(|s| valid_title(s))
        .or_else(|| {
            canvas
                .then(|| generated_title(stem))
                .filter(|s| valid_title(s))
        })
        .unwrap_or_else(|| "Visualization".into());
    Some(Visual {
        source: Source::File(path),
        title,
        wide: mode.as_deref() == Some("wide"),
        canvas,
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
    chat_parts(ChatAgent::Codex, source, streaming)
}

/// The user's explicit destination also applies to legacy provider output.
pub fn reply_parts<'a>(
    agent: ChatAgent,
    prompt: &str,
    source: &'a str,
    streaming: bool,
) -> Vec<Part<'a>> {
    let mut parts = chat_parts(agent, source, streaming);
    if let Some(request) = request(prompt) {
        for part in &mut parts {
            if let Part::Visual(visual) = part {
                visual.canvas = request == Request::Artifact;
            }
        }
    }
    parts
}

pub fn chat_parts(agent: ChatAgent, source: &str, streaming: bool) -> Vec<Part<'_>> {
    parse_parts(source, streaming, agent == ChatAgent::Codex)
}

pub(crate) fn portable_parts(source: &str) -> Vec<Part<'_>> {
    parse_parts(source, false, false)
}

fn parse_parts(source: &str, streaming: bool, allow_files: bool) -> Vec<Part<'_>> {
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
                        Tag::Paragraph if allow_files => {
                            paragraph(source, range, streaming, &mut matches)
                        }
                        Tag::CodeBlock(CodeBlockKind::Fenced(info)) => {
                            let (format, title) =
                                info.trim().split_once(' ').unwrap_or((info.trim(), ""));
                            if matches!(
                                format,
                                "visualize" | "visualize-wide" | "vibra-chart" | "vibra-artifact"
                            ) {
                                fence = Some((
                                    format.to_owned(),
                                    title.trim().to_owned(),
                                    String::new(),
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                depth += 1;
            }
            Event::Text(value) => {
                if let Some((_, _, text)) = &mut fence {
                    text.push_str(&value);
                }
            }
            Event::End(tag) => {
                depth = depth.saturating_sub(1);
                if tag == TagEnd::CodeBlock
                    && let Some((format, title, text)) = fence.take()
                {
                    let part = if streaming {
                        Part::Loading
                    } else if !closed_fence(&source[range.clone()]) || matches.len() >= MAX_VISUALS
                    {
                        Part::Unavailable
                    } else {
                        Visual::embedded(&format, Some(&title), &text)
                            .map(Part::Visual)
                            .unwrap_or(Part::Unavailable)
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
    fn every_chat_provider_accepts_named_frames_and_data_but_only_codex_can_reference_files() {
        let message = r#"```vibra-artifact Search · desktop
<input>
```

~~~vibra-artifact Search · mobile
<button>Go</button>
~~~

```vibra-chart
{"type":"line","title":"Activity","labels":["Mon"],"series":[{"name":"Searches","values":[3]}]}
```"#;
        let file = r#"::codex-inline-vis{file="artifact-test.html"}"#;
        for agent in ChatAgent::ALL {
            assert_eq!(
                chat_parts(agent, message, true),
                vec![Part::Loading, Part::Loading, Part::Loading]
            );
            let parsed = chat_parts(agent, message, false);
            assert!(matches!(&parsed[..], [
                Part::Visual(Visual { title: a, canvas: true, source: Source::Inline(_), .. }),
                Part::Visual(Visual { title: b, canvas: true, source: Source::Inline(_), .. }),
                Part::Visual(Visual { title, canvas: false, source: Source::Chart(_), .. })
            ] if a == "Search · desktop" && b == "Search · mobile" && title == "Activity"));
            if agent == ChatAgent::Codex {
                assert!(matches!(
                    &chat_parts(agent, file, false)[..],
                    [Part::Visual(Visual {
                        canvas: true,
                        source: Source::File(_),
                        ..
                    })]
                ));
            } else {
                assert_eq!(chat_parts(agent, file, false), [Part::Text(file)]);
            }
            for text in [
                "> ```vibra-artifact\n> <b>example</b>\n> ```",
                "````md\n```vibra-chart\n{}\n```\n````",
                "```html\n<h1>Plain code</h1>\n```",
            ] {
                assert_eq!(chat_parts(agent, text, false), [Part::Text(text)]);
            }
            for text in ["```vibra-chart\n{}\n```", "```vibra-artifact\n<html>"] {
                assert_eq!(chat_parts(agent, text, false), [Part::Unavailable]);
            }
        }
    }

    #[test]
    fn both_codex_reference_formats_keep_surrounding_markdown_and_width() {
        let text = "Before\n\u{e200}visualize\u{e202}{\"path\":\"/private/chart.html\",\"mode\":\"wide\",\"title\":\"Sales\"}\u{e201}\nAfter\n::codex-inline-vis{file=\"stats.html\"}\n";
        let parts = parts(text, false);
        assert!(
            matches!(parts.as_slice(),[Part::Text("Before\n"), Part::Visual(Visual{wide:true,source:Source::File(path),title,..}),Part::Text("After\n"),Part::Visual(Visual{wide:false,..})] if title=="Sales" && path=="/private/chart.html"),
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
