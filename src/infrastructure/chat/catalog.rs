//! The picker never starts a provider, checks an account or makes a request.
//! Codex lists the models available locally. Claude and Gemini accept stable aliases.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::valid_model;
use crate::domain::chat::{ChatAgent, Effort};
use crate::infrastructure::paths::read_file_limited;

#[derive(Clone, Debug)]
pub struct Model {
    pub agent: ChatAgent,
    /// None deliberately omits --model.
    pub id: Option<String>,
    pub name: String,
    pub efforts: Vec<Effort>,
}

pub fn claude_efforts(id: Option<&str>) -> &'static [Effort] {
    use Effort::*;
    match id {
        Some("haiku") => &[],
        Some("opus" | "fable") => &[Low, Medium, High, XHigh, Max],
        _ => &[Low, Medium, High],
    }
}

impl Model {
    pub fn for_id(agent: ChatAgent, id: Option<&str>) -> Self {
        let name = match (agent, id) {
            (_, None) => "Default",
            (ChatAgent::Claude, Some("fable")) => "Fable",
            (ChatAgent::Claude, Some("opus")) => "Opus",
            (ChatAgent::Claude, Some("sonnet")) => "Sonnet",
            (ChatAgent::Claude, Some("haiku")) => "Haiku",
            (ChatAgent::Gemini, Some("auto")) => "Gemini Auto",
            (ChatAgent::Gemini, Some("pro")) => "Gemini Pro",
            (ChatAgent::Gemini, Some("flash")) => "Gemini Flash",
            (_, Some(id)) => id,
        };
        Self {
            agent,
            id: id.map(str::to_owned),
            name: name.to_owned(),
            efforts: match agent {
                ChatAgent::Claude => claude_efforts(id).to_vec(),
                ChatAgent::Gemini => Vec::new(),
                ChatAgent::Codex => vec![Effort::Low, Effort::Medium, Effort::High],
            },
        }
    }

    pub fn matches(&self, agent: ChatAgent, id: Option<&str>) -> bool {
        self.agent == agent && self.id.as_deref() == id
    }

    pub fn label(&self) -> &str {
        if self.id.is_none() {
            self.agent.label()
        } else {
            &self.name
        }
    }
}

pub fn codex_home(home: Option<&Path>) -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|h| h.join(".codex")))
}

pub fn defaults() -> Vec<Model> {
    from_cache(&[])
}

pub fn load(home: Option<&Path>) -> Vec<Model> {
    let bytes = codex_home(home)
        .map(|dir| dir.join("models_cache.json"))
        .filter(|path| path.is_file())
        .and_then(|path| read_file_limited(&path, 8 * 1024 * 1024, "8 MiB").ok());
    from_cache(bytes.as_deref().unwrap_or_default())
}

#[derive(Deserialize)]
struct Cache {
    models: Vec<serde_json::Value>,
}

fn from_cache(bytes: &[u8]) -> Vec<Model> {
    let mut models = vec![Model::for_id(ChatAgent::Codex, None)];
    if let Ok(cache) = serde_json::from_slice::<Cache>(bytes) {
        let mut seen = HashSet::new();
        for entry in &cache.models {
            let Some(id) = entry["slug"].as_str() else {
                continue;
            };
            if entry["visibility"] != "list" || !valid_model(id) || !seen.insert(id) {
                continue;
            }
            let mut model = Model::for_id(ChatAgent::Codex, Some(id));
            if let Some(name) = entry["display_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 128 && !s.contains(char::is_control))
            {
                model.name = name.to_owned();
            }
            if let Some(levels) = entry["supported_reasoning_levels"].as_array() {
                model.efforts.clear();
                for level in levels {
                    if let Ok(effort) = Effort::deserialize(&level["effort"])
                        && !model.efforts.contains(&effort)
                    {
                        model.efforts.push(effort);
                    }
                }
            }
            models.push(model);
            if models.len() >= 100 {
                break;
            }
        }
    }
    for (agent, aliases) in [
        (ChatAgent::Claude, &["opus", "sonnet", "haiku", "fable"][..]),
        (ChatAgent::Gemini, &["auto", "pro", "flash"][..]),
    ] {
        models.push(Model::for_id(agent, None));
        models.extend(aliases.iter().map(|id| Model::for_id(agent, Some(id))));
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_models_advertise_only_their_supported_levels() {
        let models = from_cache(br#"{"models":[
            {"slug":"secret","visibility":"hide"},
            {"slug":"alpha;exit","visibility":"list"},
            {"slug":"alpha","visibility":"list","display_name":"Alpha model",
             "supported_reasoning_levels":[{"effort":"xhigh"},{"effort":"new"},{"effort":"persistent"},{"effort":"xhigh"}]},
            {"slug":"alpha","visibility":"list"},
            {"slug":"beta","visibility":"list","supported_reasoning_levels":[]}
        ]}"#);
        assert_eq!(
            models
                .iter()
                .filter(|m| m.agent == ChatAgent::Codex)
                .count(),
            3
        );
        assert_eq!(models[1].name, "Alpha model");
        assert_eq!(models[1].efforts, [Effort::XHigh, Effort::Persistent]);
        assert!(models[2].efforts.is_empty());
        assert!(
            models
                .iter()
                .filter(|m| m.agent == ChatAgent::Gemini)
                .all(|m| m.efforts.is_empty())
        );
    }

    #[test]
    fn missing_or_damaged_cache_still_offers_all_cli_defaults() {
        for agent in ChatAgent::ALL {
            assert!(
                from_cache(b"invalid")
                    .iter()
                    .any(|m| m.matches(agent, None))
            );
        }
    }
}
