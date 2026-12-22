//! Byte ranges belong to the current draft, never to a normalized search string.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    Path,
    Skill,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub range: Range<usize>,
    pub query: String,
}

impl Trigger {
    pub fn at(text: &str, cursor: usize) -> Option<Self> {
        let prefix = text.get(..cursor)?;
        let start = prefix.trim_end_matches(|c: char| !c.is_whitespace()).len();
        let token = &prefix[start..];
        let kind = match token.as_bytes().first()? {
            b'@' => TriggerKind::Path,
            b'$' => TriggerKind::Skill,
            b'/' if prefix[..start].rsplit('\n').next()?.trim().is_empty() => TriggerKind::Command,
            _ => return None,
        };
        let query = &token[1..];
        if query.len() > 256
            || query.contains(['"', '\'', '`'])
            || (kind != TriggerKind::Path
                && !query
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.".contains(c)))
            || (kind == TriggerKind::Skill && query.starts_with(|c: char| c.is_ascii_digit()))
        {
            return None;
        }
        // If the caret backs into a partially typed name, replace the rest of
        // that name too. Never consume trailing punctuation or the next word.
        let rest = &text[cursor..];
        let tail = rest.trim_start_matches(|c: char| {
            c.is_alphanumeric()
                || "-_".contains(c)
                || (kind == TriggerKind::Path && "./".contains(c))
        });
        Some(Self {
            kind,
            range: start..text.len() - tail.len(),
            query: query.to_owned(),
        })
    }
}

/// Quoted file references can contain spaces or escaped quotes. Keep them
/// editable as ordinary text, with a separate tint while no selection is active.
pub fn reference_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        let tail = text[offset..].trim_start();
        if tail.is_empty() {
            break;
        }
        let start = text.len() - tail.len();
        if let Some(name) = tail.strip_prefix("@\"") {
            let mut escaped = false;
            for (i, ch) in name.char_indices() {
                if ch == '\n' {
                    break;
                }
                if !escaped && ch == '"' {
                    offset = start + 3 + i;
                    ranges.push(start..offset);
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            if offset > start {
                continue;
            }
        }
        let token = tail.split_whitespace().next().unwrap_or_default();
        offset = start + token.len();
        if token.eq_ignore_ascii_case("@Visualize") || token.eq_ignore_ascii_case("@Artifact") {
            ranges.push(start..offset);
            continue;
        }
        if let Some(skill) = token.strip_prefix('$')
            && !skill.is_empty()
            && skill.starts_with(char::is_alphabetic)
            && skill
                .chars()
                .all(|c| c.is_alphanumeric() || "-_.".contains(c))
        {
            ranges.push(start..offset);
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_ranges_are_utf8_safe_and_ignore_emails_shell_sums_and_absolute_paths() {
        let text = "qué tal 🧑🏽‍💻 @src/a.rs elsewhere";
        let t = Trigger::at(text, text.find("a.rs").unwrap()).unwrap();
        assert_eq!(t.query, "src/");
        assert_eq!(&text[t.range], "@src/a.rs");
        for value in [
            "hello@example.com",
            "pay $42",
            "try /model",
            "/var/tmp",
            "foo@bar",
            "see @\"src/main.rs\"",
            "done ",
        ] {
            assert!(Trigger::at(value, value.len()).is_none(), "{value}");
        }
        assert_eq!(
            Trigger::at("one\n/mod", 8).unwrap().kind,
            TriggerKind::Command
        );
        assert_eq!(
            Trigger::at("try $test", 9).unwrap().kind,
            TriggerKind::Skill
        );
    }

    #[test]
    fn tokens_stay_identifiable_after_a_paste_or_undo() {
        let text = r#"read @"src/ñ multibyte \"quoted\".rs" with $quality-check $17 @"unfinished"#;
        let tokens: Vec<_> = reference_ranges(text)
            .into_iter()
            .map(|range| &text[range])
            .collect();
        assert_eq!(
            tokens,
            [r#"@"src/ñ multibyte \"quoted\".rs""#, "$quality-check"]
        );
    }
}
