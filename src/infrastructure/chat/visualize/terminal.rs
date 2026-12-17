//! Codex TUI materializes a browser wrapper and targets it with an OSC 8
//! hyperlink. Resolve the artifact, never run the wrapper or any file URL.
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use percent_encoding::percent_decode_str;
use uuid::Uuid;

use super::{home, thread_root, valid_stem, work_directory};
use crate::domain::chat::visualize::{self, Part, Source, Visual};

/// A completion carries a validated reference, never the assistant reply.
/// For a project output the window also checks the pane's actual directory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CodexArtifact {
    name: String,
    work: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_output: Option<PathBuf>,
    wide: bool,
}

fn project_output(cwd: &Path, directory: &Path) -> bool {
    cwd.is_absolute()
        && cwd.parent().is_some()
        && !cwd
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && [
            ".build/visualize",
            ".build/visualizations",
            "work",
            "output",
            "output/visualize",
        ]
        .iter()
        .any(|folder| cwd.join(folder).as_os_str() == directory.as_os_str())
}

impl CodexArtifact {
    pub fn from_reply(thread: Uuid, reply: &str, cwd: Option<&Path>) -> Option<Self> {
        if thread.get_version_num() != 7 || !visualize::possible(reply) {
            return None;
        }
        visualize::parts(reply, false)
            .into_iter()
            .rev()
            .find_map(|part| {
                let Part::Visual(Visual {
                    source: Source::File(path),
                    wide,
                    ..
                }) = part
                else {
                    return None;
                };
                let name = path.rsplit('/').next()?;
                valid_stem(name)?;
                let work = work_directory(thread)
                    .is_some_and(|dir| dir.join(name).as_os_str() == path.as_str());
                let output = Path::new(&path)
                    .parent()
                    .filter(|dir| cwd.is_some_and(|root| project_output(root, dir)))
                    .filter(|dir| dir.join(name).as_os_str() == path.as_str());
                if !work
                    && output.is_none()
                    && path != name
                    && TerminalTarget::local(&path)?.thread != Some(thread)
                {
                    return None;
                }
                Some(Self {
                    name: name.to_owned(),
                    work,
                    project_output: output.map(Path::to_owned),
                    wide,
                })
            })
    }

    pub fn in_pane(self, thread: Uuid, cwd: &Path) -> Option<TerminalTarget> {
        if thread.get_version_num() != 7 {
            return None;
        }
        let title = valid_stem(&self.name)?.replace(['-', '_'], " ");
        let source = if let Some(directory) = self.project_output {
            if self.work || !project_output(cwd, &directory) {
                return None;
            }
            Source::TerminalProject(directory.join(self.name))
        } else if self.work {
            Source::TerminalWork(self.name)
        } else {
            Source::File(self.name)
        };
        Some(TerminalTarget {
            thread: Some(thread),
            visual: Visual {
                source,
                title,
                wide: self.wide,
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTarget {
    pub thread: Option<Uuid>,
    pub visual: Visual,
}

impl TerminalTarget {
    /// A TUI with full disk access may withhold the generated link entirely.
    /// Let the user choose the exact fragment, with no search of their project.
    pub fn selected(path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.chars().any(char::is_control))
            .unwrap_or("Visualization")
            .to_owned();
        Self {
            thread: None,
            visual: Visual {
                source: Source::Selected(path),
                title,
                wide: false,
            },
        }
    }

    pub fn link(uri: &str) -> Option<Self> {
        if uri.len() > 8192 || !uri.starts_with("file:///") || uri.contains(['?', '#']) {
            return None;
        }
        let path = percent_decode_str(uri.strip_prefix("file://")?)
            .decode_utf8()
            .ok()?;
        Self::local(&path)
    }

    pub fn from_reference(visual: Visual) -> Option<Self> {
        let Source::File(path) = &visual.source else {
            return None;
        };
        let mut target = Self::local(path)?;
        target.visual.wide = visual.wide;
        if visual.title != "Visualization" {
            target.visual.title = visual.title;
        }
        Some(target)
    }

    fn local(path: &str) -> Option<Self> {
        if !path.contains("/visualization-viewers/") && !path.contains("/visualizations/") {
            return None;
        }
        // Codex canonicalizes CODEX_HOME when constructing viewer links.
        // Resolve only our configured root, never a path from terminal output.
        static ROOTS: OnceLock<Vec<PathBuf>> = OnceLock::new();
        let roots = ROOTS.get_or_init(|| {
            let Some(root) = home() else { return vec![] };
            let mut roots = vec![root];
            if let Ok(real) = roots[0].canonicalize()
                && real != roots[0]
            {
                roots.push(real);
            }
            roots
        });
        roots.iter().find_map(|root| Self::path(root, path))
    }

    fn path(home: &Path, path: &str) -> Option<Self> {
        if path.len() > 4096 || path.chars().any(char::is_control) {
            return None;
        }
        let relative = path.strip_prefix(home.to_str()?)?.strip_prefix('/')?;
        let parts: Vec<_> = relative.split('/').collect();
        let (thread, leaf) = match parts.as_slice() {
            [
                "visualization-viewers",
                session,
                thread,
                ".codex-viewers",
                leaf,
            ] => {
                timestamped(session)?;
                (timestamped(thread)?, *leaf)
            }
            ["visualizations", _, _, _, thread, leaf] => {
                let id = timestamped(thread)?;
                if thread_root(home, id)?.join(leaf).as_os_str() != path {
                    return None;
                }
                (id, *leaf)
            }
            _ => return None,
        };
        let stem = valid_stem(leaf)?;
        Some(Self {
            thread: Some(thread),
            visual: Visual {
                title: stem.replace(['-', '_'], " "),
                source: Source::File(leaf.into()),
                wide: false,
            },
        })
    }
}

fn timestamped(text: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(text).ok()?;
    (id.get_version_num() == 7 && id.to_string() == text).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SESSION: &str = "019b5750-7c72-7777-8050-07645fda4e5a";
    const THREAD: &str = "019b5750-7c72-7777-8050-07645fda4e5b";

    fn reference(path: impl AsRef<Path>) -> String {
        format!(
            "\u{e200}visualize\u{e202}{}\u{e201}",
            serde_json::json!({"path": path.as_ref(), "mode":"wide"})
        )
    }

    #[test]
    fn completed_replies_are_bound_to_the_hook_thread_and_output_directory() {
        let thread = timestamped(THREAD).unwrap();
        let other = timestamped(SESSION).unwrap();
        let native = thread_root(&home().unwrap(), thread).unwrap();
        let work = work_directory(thread).unwrap();
        for (root, source) in [
            (&native, Source::File("demo.html".into())),
            (&work, Source::TerminalWork("demo.html".into())),
        ] {
            let reply = reference(root.join("demo.html"));
            let artifact = CodexArtifact::from_reply(thread, &reply, None).unwrap();
            let target = artifact.in_pane(thread, Path::new("/")).unwrap();
            assert_eq!(target.thread, Some(thread));
            assert_eq!(target.visual.source, source);
            assert!(target.visual.wide);
            assert!(CodexArtifact::from_reply(other, &reply, None).is_none());
            for invalid in [
                reference(root.join("../demo.html")),
                reference(root.join("sub/demo.html")),
                reference(root.join("bad%2fname.html")),
                format!("```txt\n{reply}\n```"),
                format!("> {reply}"),
                format!("Example: {reply}"),
            ] {
                assert!(
                    CodexArtifact::from_reply(thread, &invalid, None).is_none(),
                    "{invalid}"
                );
            }
        }
        for invalid in [
            "<div>raw html</div>",
            "```visualize\n<p>not a file</p>\n```",
            "::codex-inline-vis{file=\"../../other.html\"}",
            "::codex-inline-vis{file=\"/tmp/demo.html\"}",
        ] {
            assert!(
                CodexArtifact::from_reply(thread, invalid, None).is_none(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn project_outputs_need_a_matching_project_on_both_sides_of_the_hook() {
        let id = timestamped(THREAD).unwrap();
        let cwd = Path::new("/Users/test/Project A");
        let other = Path::new("/Users/test/Project B");
        for folder in [".build/visualize", "work", "output/visualize", "output"] {
            let file = cwd.join(folder).join("demo.html");
            let reply = reference(&file);
            assert!(CodexArtifact::from_reply(id, &reply, None).is_none());
            assert!(CodexArtifact::from_reply(id, &reply, Some(other)).is_none());
            let a = CodexArtifact::from_reply(id, &reply, Some(cwd)).unwrap();
            assert!(a.clone().in_pane(id, other).is_none());
            let target = a.in_pane(id, cwd).unwrap();
            assert_eq!(target.visual.source, Source::TerminalProject(file));
            assert!(target.visual.wide);
        }
        for file in [
            "demo.html",
            "public/demo.html",
            "work/sub/demo.html",
            "work/../work/demo.html",
            "work/./demo.html",
            "work//demo.html",
            ".build/visualize/bad%2fname.html",
        ] {
            let reply = reference(cwd.join(file));
            assert!(
                CodexArtifact::from_reply(id, &reply, Some(cwd)).is_none(),
                "{file}"
            );
        }
        let forged:CodexArtifact=serde_json::from_value(serde_json::json!({
            "name":"demo.html","work":false,"wide":true,"project_output":"/Users/test/Project A/.git"
        })).unwrap();
        assert!(forged.in_pane(id, cwd).is_none());
    }

    #[test]
    fn terminal_results_keep_the_latest_valid_reference_and_revalidate_on_receipt() {
        let id = timestamped(THREAD).unwrap();
        let raw = "::codex-inline-vis{file=\"first.html\"}\n::codex-inline-vis{file=\"last.html\"}";
        let artifact = CodexArtifact::from_reply(id, raw, None).unwrap();
        assert_eq!(artifact.name, "last.html");
        assert!(!artifact.work);
        assert!(artifact.in_pane(Uuid::new_v4(), Path::new("/")).is_none());
        for name in ["../evil.html", "/tmp/data.html", "demo.js", "", "a/b.html"] {
            let forged: CodexArtifact =
                serde_json::from_value(serde_json::json!({"name":name, "work":true, "wide":false}))
                    .unwrap();
            assert!(forged.in_pane(id, Path::new("/")).is_none());
        }
    }

    #[test]
    fn codex_viewer_uses_the_artifact_thread_even_on_resume() {
        let home = Path::new("/Users/A Name/.codex");
        let viewer = format!(
            "{}/visualization-viewers/{SESSION}/{THREAD}/.codex-viewers/work-plan.html",
            home.display()
        );
        let target = TerminalTarget::path(home, &viewer).unwrap();
        assert_eq!(target.thread.unwrap().to_string(), THREAD);
        assert_eq!(target.visual.source, Source::File("work-plan.html".into()));
        let file = thread_root(home, target.thread.unwrap())
            .unwrap()
            .join("work-plan.html");
        assert_eq!(
            TerminalTarget::path(home, file.to_str().unwrap()),
            Some(target)
        );
        for invalid in [
            viewer.replace(SESSION, ".."),
            viewer
                .replace(THREAD, SESSION)
                .replace(SESSION, "not-a-thread"),
            viewer.replace("work-plan", "../work-plan"),
            viewer.replace(".codex-viewers", "custom"),
            viewer.replace("/.codex/", "/.codex-else/"),
            viewer.replace(".html", ".svg"),
            format!(
                "{}/visualizations/1999/01/02/{THREAD}/work-plan.html",
                home.display()
            ),
        ] {
            assert!(TerminalTarget::path(home, &invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn viewer_urls_and_raw_references_both_bind_to_the_local_codex_root() {
        let home = home().unwrap();
        let id = timestamped(THREAD).unwrap();
        let file = thread_root(&home, id).unwrap().join("demo.html");
        let link = format!("file://{}", file.display()).replace(' ', "%20");
        let target = TerminalTarget::link(&link).unwrap();
        let line = format!(
            "\u{e200}visualize\u{e202}{}\u{e201}",
            serde_json::json!({
                "path":file, "mode":"wide", "title":"Demo"
            })
        );
        let reference = crate::domain::chat::visualize::reference(&line).unwrap();
        let raw = TerminalTarget::from_reference(reference).unwrap();
        assert_eq!(target.thread, raw.thread);
        assert_eq!(target.visual.source, raw.visual.source);
        assert!(raw.visual.wide);
        assert_eq!(raw.visual.title, "Demo");
        for invalid in [
            "file:///tmp/other.html",
            "file://example.org/remote.html",
            "https://example.org/",
            &format!("{link}#a"),
            &link.replace("demo.html", "%2E%2E%2Fdemo.html"),
        ] {
            assert!(TerminalTarget::link(invalid).is_none());
        }
    }
}
