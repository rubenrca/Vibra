//! Name-only discovery for the local composer. Never execute skill hooks or
//! include skill file contents in chat prompts.
use std::{collections::BTreeMap, fs, io::Read, path::Path};

use crate::domain::chat::ChatAgent;

pub struct Skill {
    pub name: String,
    pub scope: &'static str,
}

pub fn discover(agent: ChatAgent, project: &Path, home: Option<&Path>) -> Vec<Skill> {
    let mut entries = BTreeMap::new();
    let source = match agent {
        ChatAgent::Codex => ".codex/skills",
        ChatAgent::Claude => ".claude/skills",
        ChatAgent::Gemini => ".gemini/skills",
    };
    for (base, scope) in [(Some(project), "Project"), (home, "Personal")] {
        let Some(base) = base else {
            continue;
        };
        scan(&base.join(source), scope, &mut entries);
        if agent != ChatAgent::Claude {
            scan(&base.join(".agents/skills"), scope, &mut entries);
        }
    }
    if agent == ChatAgent::Codex
        && let Some(base) = super::catalog::codex_home(home)
    {
        let skills = base.join("skills");
        if home.is_none_or(|home| base != home.join(".codex")) {
            scan(&skills, "Personal", &mut entries);
        }
        scan(&skills.join(".system"), "System", &mut entries);
    }
    entries
        .entry("visualize".into())
        .or_insert("Interactive visual in this chat");
    entries
        .into_iter()
        .map(|(name, scope)| Skill { name, scope })
        .collect()
}

fn scan(dir: &Path, scope: &'static str, entries: &mut BTreeMap<String, &'static str>) {
    let Ok(children) = fs::read_dir(dir) else {
        return;
    };
    for entry in children.take(512).flatten() {
        let path = entry.path().join("SKILL.md");
        if !path.is_file() {
            continue;
        }
        let fallback = entry.file_name();
        let Some(fallback) = fallback.to_str() else {
            continue;
        };
        let name = declared_name(&path).unwrap_or_else(|| fallback.to_owned());
        if !name.is_empty()
            && name.len() <= 96
            && name
                .chars()
                .all(|ch| ch.is_alphanumeric() || "._-".contains(ch))
        {
            entries.entry(name).or_insert(scope);
        }
    }
}

fn declared_name(path: &Path) -> Option<String> {
    let mut header = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut header)
        .ok()?;
    let header = String::from_utf8_lossy(&header);
    let mut lines = header.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    lines.take_while(|s| s.trim() != "---").find_map(|s| {
        s.strip_prefix("name:")
            .map(|value| value.trim().trim_matches(['\'', '"']).to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_follow_the_provider_and_prefer_project_names() {
        let home = std::env::temp_dir().join(format!("vibra-skill-{}", uuid::Uuid::new_v4()));
        let project = home.join("workspace");
        for path in [
            project.join(".agents/skills/tool"),
            home.join(".agents/skills/tool"),
            home.join(".claude/skills/other"),
        ] {
            fs::create_dir_all(&path).unwrap();
            fs::write(
                path.join("SKILL.md"),
                "---\nname: 'analyze'\n---\nprivate content",
            )
            .unwrap();
        }
        let skills = discover(ChatAgent::Gemini, &project, Some(&home));
        assert_eq!(skills.len(), 2);
        assert_eq!(skills[1].name, "visualize");
        assert_eq!(skills[0].name, "analyze");
        assert_eq!(skills[0].scope, "Project");
        assert_eq!(
            discover(ChatAgent::Claude, &project, Some(&home))[0].scope,
            "Personal"
        );
        fs::remove_dir_all(home).unwrap();
    }
}
