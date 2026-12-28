//! One complete document per publication. No terminal screen scraping,
//! temporary files, file paths, remote URLs or access to other panes.
mod mcp;
pub(crate) mod skill;

use super::{cli, types::AutomationCommand};
use crate::domain::chat::visualize::{MAX_BYTES, Visual, valid_title};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::io::{self, IsTerminal, Read};

const HELP: &str = r#"Vibra Visualize
  visualize [--title NAME] [--format html|chart]   Publish UTF-8 stdin
  visualize --format image [--title NAME]          Publish PNG, JPEG or WebP stdin
  visualize demo                                   Try a two-frame design board
  visualize demo chart                             Explore a sample chart
  visualize guide                                  Show the authoring guide
  visualize setup|status|uninstall                 Manage the portable agent skill
  visualize mcp                                    Use the MCP stdio transport

Inside a Vibra terminal, pipe a complete fragment or chart to "$VIBRA_CLI" visualize.
Publish a new revision from the same pane to update its canvas."#;

const GUIDE: &str = include_str!("visuals/vibra-visualize/SKILL.md");
/// Resolve the executable in the server's own terminal. Do not bake an
/// installation path, a socket or a pane capability into client settings.
pub(crate) const MCP_CONFIG: &str = r#"{
  "mcpServers": {
    "vibra": {
      "command": "/bin/sh",
      "args": ["-c", "exec \"$VIBRA_CLI\" visualize mcp"]
    }
  }
}"#;
const DESIGNS: &[(&str, &str)] = &[
    (
        "Forma · Design system",
        include_str!("visuals/demo-system.html"),
    ),
    (
        "Forma · Landing page",
        include_str!("visuals/demo-page.html"),
    ),
];
const DEMO: &str = r#"{"title":"Path covered by tower site","type":"bar","unit":"%","labels":["Harbor","Bridge","Cove","Pier"],"series":[{"name":"Ember","values":[12,31,28,17]},{"name":"Frost","values":[24,48,43,36]}]}"#;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Html,
    Chart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    format: Format,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    // Predictable upper bound on JSON wire size, even for quote-heavy code.
    base64: String,
}

impl Publication {
    fn new(format: Format, title: Option<&str>, data: &str) -> Result<Self> {
        ensure!(data.len() <= MAX_BYTES, "Visuals are limited to 1 MB.");
        ensure!(
            title.is_none_or(valid_title),
            "Use a short, single-line title."
        );
        Ok(Self {
            format,
            title: title.map(str::to_owned),
            base64: STANDARD.encode(data),
        })
    }

    /// Revalidate at the receiving end. The peer may not be our CLI.
    pub(crate) fn into_visual(self) -> Result<Visual> {
        ensure!(
            self.title.as_deref().is_none_or(valid_title),
            "Use a short, single-line title."
        );
        let data = STANDARD
            .decode(self.base64)
            .context("Invalid visual payload.")?;
        let body = std::str::from_utf8(&data).context("Expected UTF-8 visual content.")?;
        let (label, error) = match self.format {
            Format::Html => (
                "vibra-artifact",
                "Expected a nonempty HTML fragment up to 1 MB.",
            ),
            Format::Chart => (
                "vibra-chart",
                "Invalid chart. Use a title, type (line or bar), labels and one to six named numeric series matching the labels. See visualize guide.",
            ),
        };
        Visual::embedded(label, self.title.as_deref(), body).context(error)
    }
}

pub(super) fn from_reply(text: &str) -> Vec<Publication> {
    use crate::domain::chat::{
        MAX_REPLY_BYTES,
        visualize::{Part, Source, portable_parts},
    };
    if text.len() > MAX_REPLY_BYTES || !text.contains("vibra-") {
        return vec![];
    }
    // This parser intentionally has no provider-specific file transport.
    portable_parts(text)
        .into_iter()
        .filter_map(|part| {
            let Part::Visual(visual) = part else {
                return None;
            };
            let (format, data) = match visual.source {
                Source::Inline(html) if visual.canvas => (Format::Html, html),
                Source::Chart(spec) => (Format::Chart, spec),
                _ => return None,
            };
            Publication::new(format, Some(&visual.title), &data).ok()
        })
        .collect()
}

fn publish(publication: Publication) -> Result<()> {
    // Terminal multiplexers and agent subprocesses can replace TERM_PROGRAM.
    // The receiving pane authenticates the capability, never the process name.
    ensure!(
        std::env::var_os("VIBRA_CHAT").is_none_or(|s| s.is_empty())
            && std::env::var_os("VIBRA_SESSION_ID")
                .is_none_or(|id| Some(id) == std::env::var_os("VIBRA_PANE_ID")),
        "Run this inside a Vibra terminal with its original environment."
    );
    cli::send(AutomationCommand::PublishVisual { publication }, false)?;
    Ok(())
}

pub(super) fn run(args: &[String]) -> Result<()> {
    if let [mode, kind] = args
        && mode == "demo"
        && kind == "chart"
    {
        publish(Publication::new(Format::Chart, None, DEMO)?)?;
        println!("Published sample data in Vibra.");
        return Ok(());
    }
    if let [mode] = args {
        match mode.as_str() {
            "-h" | "--help" | "help" => {
                println!("{HELP}");
                return Ok(());
            }
            "guide" => {
                println!("{GUIDE}");
                return Ok(());
            }
            "mcp" => return mcp::run(),
            "setup" | "status" | "uninstall" => return skill::run(mode),
            "demo" => {
                for (title, fragment) in DESIGNS {
                    publish(Publication::new(Format::Html, Some(title), fragment)?)?;
                }
                println!("Published two designs in Vibra. Double-click a frame to try it.");
                return Ok(());
            }
            _ => {}
        }
    }
    if args.is_empty() && io::stdin().is_terminal() {
        println!("{HELP}");
        return Ok(());
    }
    publish(input(args, io::stdin().lock())?)?;
    println!("Published in Vibra.");
    Ok(())
}

fn input(args: &[String], reader: impl Read) -> Result<Publication> {
    let mut title = None;
    let mut format = None;
    for pair in args.chunks(2) {
        let [opt, value] = pair else { bail!("{HELP}") };
        match opt.as_str() {
            "--title" if title.is_none() => title = Some(value.as_str()),
            "--format" if format.is_none() => {
                format = Some(match value.as_str() {
                    "html" | "chart" | "image" => value.as_str(),
                    _ => bail!("Expected --format html, chart or image."),
                });
            }
            _ => bail!("{HELP}"),
        }
    }
    // Convert on the CLI side. The app never opens a path from the agent
    // and only receives the usual bounded, self-contained snapshot.
    if format == Some("image") {
        use crate::infrastructure::{chat::visualize::image_fragment, images::MAX_FILE_BYTES};
        let mut bytes = Vec::new();
        reader
            .take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        let html =
            image_fragment(&bytes).context("Expected a PNG, JPEG or WebP image up to 32 MiB.")?;
        return Publication::new(Format::Html, title.or(Some("Reference")), &html);
    }
    let mut text = String::new();
    reader
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .context("Could not read UTF-8 visual content on stdin.")?;
    let format = if format == Some("chart") {
        Format::Chart
    } else {
        Format::Html
    };
    Publication::new(format, title, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{domain::chat::visualize::Source, infrastructure::automation::types::*};

    #[test]
    fn copied_mcp_config_has_no_credentials_or_device_paths() {
        let config: serde_json::Value = serde_json::from_str(MCP_CONFIG).unwrap();
        let command = &config["mcpServers"]["vibra"];
        assert_eq!(command["command"], "/bin/sh");
        assert_eq!(command["args"][1], r#"exec "$VIBRA_CLI" visualize mcp"#);
        assert!(!MCP_CONFIG.contains("TOKEN"));
    }

    #[test]
    fn demo_is_a_pair_of_independent_interactive_designs() {
        assert_eq!(DESIGNS.len(), 2);
        assert_ne!(DESIGNS[0].0, DESIGNS[1].0);
        for &(name, fragment) in DESIGNS {
            let v = Publication::new(Format::Html, Some(name), fragment)
                .unwrap()
                .into_visual()
                .unwrap();
            assert_eq!(v.title, name);
            assert!(v.canvas);
            assert!(fragment.contains("data-vibra-width="));
            assert!(fragment.contains("window.openai.setWidgetState"));
            assert!(!fragment.contains("https://"));
        }
    }

    #[test]
    fn full_sized_snapshot_fits_the_wire_budget_and_cannot_name_a_file() {
        let body = "\"".repeat(MAX_BYTES);
        let publication = input(&["--title".into(), "My sketch".into()], body.as_bytes()).unwrap();
        let envelope = AutomationEnvelope {
            pane_id: uuid::Uuid::new_v4(),
            token: uuid::Uuid::new_v4(),
            command: AutomationCommand::PublishVisual { publication },
            detached: false,
        };
        let json = serde_json::to_vec(&envelope).unwrap();
        assert!((json.len() as u64) < MAX_AUTOMATION_REQUEST_BYTES);
        let decoded: AutomationEnvelope = serde_json::from_slice(&json).unwrap();
        let AutomationCommand::PublishVisual { publication } = decoded.command else {
            panic!()
        };
        let visual = publication.into_visual().unwrap();
        assert_eq!(visual.title, "My sketch");
        assert_eq!(visual.source, Source::Inline(body.into()));
        assert!(
            serde_json::from_str::<Publication>(
                r#"{"format":"html","path":"/tmp/demo.html","base64":"YQ=="}"#
            )
            .is_err()
        );
        assert!(input(&["/etc/file".into()], &b""[..]).is_err());
    }

    #[test]
    fn malformed_or_excessive_input_fails_closed() {
        assert!(input(&[], &vec![b'x'; MAX_BYTES + 1][..]).is_err());
        assert!(input(&[], &b"\xff"[..]).is_err());
        for text in ["", "  ", "a\0b"] {
            assert!(input(&[], text.as_bytes()).unwrap().into_visual().is_err());
        }
        assert!(Publication::new(Format::Html, Some("a\nb"), "abc").is_err());
        let mut forged = Publication::new(Format::Html, None, "abc").unwrap();
        forged.title = Some("a\nb".into());
        assert!(forged.into_visual().is_err());
        let chart = ["--format".into(), "chart".into()];
        assert!(input(&chart, &b"{}"[..]).unwrap().into_visual().is_err());
        assert!(matches!(
            input(&chart, DEMO.as_bytes())
                .unwrap()
                .into_visual()
                .unwrap()
                .source,
            Source::Chart(_)
        ));
    }
}
