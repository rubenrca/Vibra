//! A terminal pane and its PID are ephemeral. A verified agent session
//! plus the original project can offer the same board after a restart.
//! Save only published frames, never terminal output, widget state, local
//! file-picker paths, capabilities or library permissions.
use super::{ArtifactTarget, MAX_BYTES, Source, open_regular, read_regular, valid_stem};
use crate::{
    domain::{
        agents::AgentKind,
        chat::visualize::{MAX_BOARD_FRAMES, Visual, valid_title},
    },
    infrastructure::{paths, terminal_support::codex_resume_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_JSON: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SessionBoard {
    pub kind: AgentKind,
    pub thread: Uuid,
    pub cwd: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Index {
    owner: SessionBoard,
    frames: Vec<Frame>,
}

#[derive(Serialize, Deserialize)]
struct Frame {
    title: String,
    contents: Contents,
}

#[derive(Serialize, Deserialize)]
enum Contents {
    Codex {
        name: String,
        work: bool,
        #[serde(default)]
        wide: bool,
    },
    Html(String),
    Chart(String),
}

impl SessionBoard {
    pub fn new(kind: AgentKind, thread: Uuid, cwd: PathBuf) -> Option<Self> {
        (cwd.is_absolute()
            && !thread.is_nil()
            && (kind != AgentKind::Codex || thread.get_version_num() == 7))
            .then_some(Self { kind, thread, cwd })
    }

    pub fn resumed(pid: u32, cwd: PathBuf) -> Option<Self> {
        Self::new(AgentKind::Codex, codex_resume_id(pid)?, cwd)
    }

    pub(super) fn filename(&self) -> String {
        let project = Sha256::digest(self.cwd.as_os_str().as_encoded_bytes());
        format!("{}-{}-{project:x}.json", self.kind.cli_name(), self.thread)
    }

    pub(super) fn directory() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        Some(paths::application_support_directory()?.join("Boards"))
    }

    fn path(&self) -> Option<PathBuf> {
        Some(Self::directory()?.join(self.filename()))
    }

    fn decode(&self, frame: Frame) -> Option<ArtifactTarget> {
        if !valid_title(&frame.title) {
            return None;
        }
        let visual = match frame.contents {
            Contents::Codex { name, work, wide } if self.kind == AgentKind::Codex => {
                valid_stem(&name)?;
                Visual {
                    title: frame.title,
                    source: if work {
                        Source::TerminalWork(name)
                    } else {
                        Source::File(name)
                    },
                    wide,
                    canvas: true,
                }
            }
            Contents::Html(body) => Visual::embedded("vibra-artifact", Some(&frame.title), &body)?,
            Contents::Chart(body) => Visual::embedded("vibra-chart", Some(&frame.title), &body)?,
            _ => return None,
        };
        let thread = (!visual.source.embedded()).then_some(self.thread);
        Some(ArtifactTarget { thread, visual })
    }

    fn encode(&self, target: &ArtifactTarget) -> Option<Frame> {
        if !valid_title(&target.visual.title) || target.thread.is_some_and(|id| id != self.thread) {
            return None;
        }
        let contents = match &target.visual.source {
            Source::File(name) | Source::TerminalWork(name)
                if self.kind == AgentKind::Codex && target.thread == Some(self.thread) =>
            {
                valid_stem(name)?;
                Contents::Codex {
                    name: name.clone(),
                    work: matches!(target.visual.source, Source::TerminalWork(_)),
                    wide: target.visual.wide,
                }
            }
            Source::Inline(body) if body.len() <= MAX_BYTES => Contents::Html(body.to_string()),
            Source::Chart(body) if body.len() <= MAX_BYTES => Contents::Chart(body.to_string()),
            _ => return None,
        };
        Some(Frame {
            title: target.visual.title.clone(),
            contents,
        })
    }

    fn read_at(&self, path: &Path) -> Option<Vec<ArtifactTarget>> {
        let data = read_regular(path, MAX_JSON)?;
        let index: Index = serde_json::from_str(&data).ok()?;
        if &index.owner != self || index.frames.len() > MAX_BOARD_FRAMES {
            return None;
        }
        Some(
            index
                .frames
                .into_iter()
                .filter_map(|f| self.decode(f))
                .collect(),
        )
    }

    // Check a referenced file without loading it into WebKit. The document
    // loader revalidates it independently after the user's click.
    fn available(&self, target: &ArtifactTarget, home: Option<&Path>) -> bool {
        let file = match &target.visual.source {
            Source::File(name) => home.and_then(|root| super::native_path(root, self.thread, name)),
            Source::TerminalWork(name) => {
                super::work_directory(self.thread).map(|dir| dir.join(name))
            }
            source => return source.embedded(),
        };
        file.and_then(|path| open_regular(&path))
            .and_then(|f| f.metadata().ok())
            .is_some_and(|m| (1..=MAX_BYTES as u64).contains(&m.len()))
    }

    pub fn load(&self) -> Vec<ArtifactTarget> {
        let Some(path) = self.path() else {
            return vec![];
        };
        let home = super::home().and_then(|root| root.canonicalize().ok());
        self.load_at(&path, home.as_deref())
    }

    /// Both user actions share the same read-only lookup. Recheck each file
    /// at click time in case it was removed or replaced since session start.
    pub(super) fn lookup_at(
        &self,
        root: &Path,
        boards: Option<&Path>,
        allow_embedded: bool,
    ) -> Vec<ArtifactTarget> {
        let path = boards.map(|directory| directory.join(self.filename()));
        self.available_frames(path.as_deref(), Some(root), allow_embedded)
    }

    fn available_frames(
        &self,
        path: Option<&Path>,
        home: Option<&Path>,
        allow_embedded: bool,
    ) -> Vec<ArtifactTarget> {
        let mut frames = path.and_then(|path| self.read_at(path)).unwrap_or_default();
        frames.retain(|target| {
            (allow_embedded || target.thread_file()) && self.available(target, home)
        });
        if frames.is_empty()
            && self.kind == AgentKind::Codex
            && let Some(root) = home
            && (super::thread_root(root, self.thread).is_some_and(|p| p.is_dir())
                || super::work_directory(self.thread).is_some_and(|p| p.is_dir()))
        {
            frames = super::recovery::previous_frames(root, self.thread, &self.cwd);
            frames.retain(|target| self.available(target, home));
        }
        frames
    }

    pub(super) fn load_at(&self, path: &Path, home: Option<&Path>) -> Vec<ArtifactTarget> {
        let frames = self.available_frames(Some(path), home, true);
        // A future text-only conversation can push the reference out of the
        // bounded transcript window. Only a verified session can index names.
        if !frames.is_empty()
            && !path.exists()
            && let Err(err) = self.update_at(path, frames.clone(), std::iter::empty())
        {
            eprintln!("Could not index the resumed board: {err}");
        }
        frames
    }

    fn save_at(&self, path: &Path, targets: &[ArtifactTarget]) -> anyhow::Result<()> {
        let mut index = Index {
            owner: self.clone(),
            frames: targets
                .iter()
                .rev()
                .filter_map(|t| self.encode(t))
                .take(MAX_BOARD_FRAMES)
                .collect(),
        };
        index.frames.reverse();
        while !index.frames.is_empty() {
            let bytes = serde_json::to_vec(&index)?;
            if bytes.len() <= MAX_JSON {
                return paths::atomic_write(path, &bytes);
            }
            index.frames.remove(0);
        }
        Ok(())
    }

    fn update_at(
        &self,
        path: &Path,
        previous: Vec<ArtifactTarget>,
        incoming: impl Iterator<Item = ArtifactTarget>,
    ) -> anyhow::Result<()> {
        let Some(parent) = path.parent() else {
            anyhow::bail!("Missing board directory")
        };
        std::fs::create_dir_all(parent)?;
        anyhow::ensure!(
            parent.canonicalize()? == parent,
            "Unexpected board directory"
        );
        // Two Vibra windows can resume the same session simultaneously.
        paths::with_exclusive_file_lock(path, || {
            let mut frames = self.read_at(path).unwrap_or(previous);
            for target in incoming {
                if target.thread.is_some_and(|id| id != self.thread)
                    || !(target.visual.source.embedded() || target.thread_file())
                {
                    continue;
                }
                frames.retain(|old| old.visual.title != target.visual.title);
                frames.push(target);
            }
            self.save_at(path, &frames)
        })
    }

    /// A single ordered writer per live session. Closing the pane drops the
    /// sender and drains outstanding publications without blocking AppKit.
    pub async fn record(self, updates: async_channel::Receiver<ArtifactTarget>) {
        let Some(path) = self.path() else { return };
        while let Ok(target) = updates.recv().await {
            let batch = std::iter::once(target)
                .chain(std::iter::from_fn(|| updates.try_recv().ok()).take(MAX_BOARD_FRAMES - 1));
            if let Err(err) = self.update_at(&path, vec![], batch) {
                eprintln!("Could not save the session board: {err}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    struct Fixture {
        key: SessionBoard,
        index: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("vibra-board-{}", Uuid::new_v4()));
            let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
            let key = SessionBoard::new(AgentKind::Codex, thread, root.clone()).unwrap();
            let index = root.join("Boards").join(key.filename());
            Self { key, index }
        }

        fn file(&self, name: &str) -> ArtifactTarget {
            ArtifactTarget {
                thread: Some(self.key.thread),
                visual: Visual {
                    title: name.into(),
                    source: Source::File(name.into()),
                    wide: true,
                    canvas: true,
                },
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.key.cwd);
        }
    }

    fn card(title: &str, body: &str) -> ArtifactTarget {
        ArtifactTarget {
            thread: None,
            visual: Visual::embedded("vibra-artifact", Some(title), body).unwrap(),
        }
    }

    #[test]
    fn saved_board_is_private_and_requires_the_same_agent_session_and_project() {
        let f = Fixture::new();
        let thread = f.key.thread;
        let frame = f.file("artifact-index.html");
        let file = super::super::thread_root(&f.key.cwd, thread)
            .unwrap()
            .join("artifact-index.html");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "<p>File content stays here</p>").unwrap();
        let inline = card("Pricing", "<div>Starter</div>");
        let chart = ArtifactTarget {
            thread: None,
            visual: Visual::embedded("vibra-chart",None,r#"{"type":"line","title":"Power","labels":["A","B"],"series":[{"name":"Load","values":[1,2]}]}"#).unwrap(),
        };
        let mut work = f.file("artifact-work.html");
        work.visual.source = Source::TerminalWork("artifact-work.html".into());
        let frames = vec![frame.clone(), inline.clone(), chart.clone(), work];
        f.key.save_at(&f.index, &frames).unwrap();
        assert_eq!(
            fs::metadata(&f.index).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            !fs::read_to_string(&f.index)
                .unwrap()
                .contains("File content")
        );
        assert_eq!(f.key.read_at(&f.index).unwrap(), frames);
        for other in [
            SessionBoard {
                cwd: f.key.cwd.join("other"),
                ..f.key.clone()
            },
            SessionBoard {
                thread: Uuid::new_v4(),
                ..f.key.clone()
            },
            SessionBoard {
                kind: AgentKind::Claude,
                ..f.key.clone()
            },
        ] {
            assert_ne!(other.filename(), f.key.filename());
            assert!(other.read_at(&f.index).is_none());
        }
        let load = || f.key.load_at(&f.index, Some(&f.key.cwd));
        assert_eq!(
            f.key.lookup_at(&f.key.cwd, f.index.parent(), false),
            std::slice::from_ref(&frame),
            "title-only recovery cannot authorize inline HTML or chart data"
        );
        assert_eq!(f.key.lookup_at(&f.key.cwd, f.index.parent(), true), load());
        assert_eq!(load(), [frame, inline.clone(), chart.clone()]);
        fs::remove_file(&file).unwrap();
        symlink(&f.index, &file).unwrap();
        assert_eq!(load(), [inline, chart]);
        let linked = f.index.with_extension("linked");
        symlink(&f.index, &linked).unwrap();
        assert!(f.key.read_at(&linked).is_none());
    }

    #[test]
    fn only_published_content_or_owned_thread_filenames_can_be_archived() {
        let f = Fixture::new();
        let mut foreign = f.file("artifact-private.html");
        foreign.thread = Some(Uuid::new_v4());
        let mut project = f.file("other.html");
        project.visual.source = Source::TerminalProject(f.key.cwd.join("output/other.html"));
        let safe = card("Screen", "<button>Start</button>");
        let files = [
            foreign,
            project,
            ArtifactTarget::selected(f.key.cwd.join("file.html")),
            f.file("../outside.html"),
            safe.clone(),
        ];
        f.key.save_at(&f.index, &files).unwrap();
        assert_eq!(f.key.read_at(&f.index).unwrap(), [safe]);
        assert!(
            f.key
                .decode(Frame {
                    title: "Misleading".into(),
                    contents: Contents::Codex {
                        name: "../outside.html".into(),
                        work: true,
                        wide: false,
                    },
                })
                .is_none()
        );
        fs::write(&f.index, "{").unwrap();
        assert!(f.key.load_at(&f.index, None).is_empty());
    }

    #[test]
    fn resumed_writers_merge_frames_limit_history_and_replace_existing_titles() {
        let f = Fixture::new();
        let update = |frames: Vec<ArtifactTarget>| {
            f.key
                .update_at(&f.index, vec![], frames.into_iter())
                .unwrap();
        };
        update(
            (0..MAX_BOARD_FRAMES + 2)
                .map(|i| card(&format!("Page {i}"), "Draft"))
                .collect(),
        );
        update(vec![card("Page 3", "Final")]);
        let frames = f.key.read_at(&f.index).unwrap();
        assert_eq!(frames.len(), MAX_BOARD_FRAMES);
        assert_eq!(frames.first().unwrap().visual.title, "Page 2");
        assert_eq!(frames.last(), Some(&card("Page 3", "Final")));
        assert_eq!(
            frames.iter().filter(|f| f.visual.title == "Page 3").count(),
            1
        );
        let link = f.key.cwd.join("Linked boards");
        symlink(f.index.parent().unwrap(), &link).unwrap();
        assert!(
            f.key
                .update_at(&link.join("test.json"), vec![], frames.into_iter())
                .is_err()
        );
        assert!(!link.join("test.json").exists());
    }
}
