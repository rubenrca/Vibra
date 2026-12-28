//! Prefer a withheld link's current result. If a later turn interrupted it,
//! the user can still open the board of this exact local conversation.
use super::{ArtifactTarget, CodexArtifact, SessionBoard, home, open_regular, read_regular};
use crate::{domain::agents::AgentKind, infrastructure::terminal_support::codex_resume_id};
use chrono::DateTime;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum VisualLookup {
    Artifact,
    Board,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Recovered {
    Current(ArtifactTarget),
    Board(Vec<ArtifactTarget>),
}

impl VisualLookup {
    pub fn resolve(
        self,
        session: Option<Uuid>,
        pid: Option<u32>,
        title: &str,
        cwd: &Path,
    ) -> Option<Recovered> {
        let root = home()?.canonicalize().ok()?;
        let explicit = session.or_else(|| pid.and_then(codex_resume_id));
        self.resolve_at(
            &root,
            SessionBoard::directory().as_deref(),
            explicit,
            title,
            cwd,
        )
    }

    fn resolve_at(
        self,
        root: &Path,
        boards: Option<&Path>,
        explicit: Option<Uuid>,
        title: &str,
        cwd: &Path,
    ) -> Option<Recovered> {
        let thread = explicit.or_else(|| index_match(root, title, cwd))?;
        let key = SessionBoard::new(AgentKind::Codex, thread, cwd.to_owned())?;
        if self == Self::Artifact
            && let Some(target) = recover(root, thread, cwd)
        {
            return Some(Recovered::Current(target));
        }
        // A terminal title is only a hint. Require matching session metadata
        // and never let that hint authorize an embedded publication or write.
        if explicit.is_none() {
            verified_rollout(root, thread, cwd)?;
        }
        let frames = key.lookup_at(root, boards, explicit.is_some());
        (!frames.is_empty()).then_some(Recovered::Board(frames))
    }
}

fn index_match(root: &Path, title: &str, cwd: &Path) -> Option<Uuid> {
    #[derive(Deserialize)]
    struct Entry {
        id: Uuid,
        thread_name: String,
    }
    let title = title.trim();
    if title.is_empty()
        || title.eq_ignore_ascii_case("codex")
        || title.eq_ignore_ascii_case("terminal")
    {
        return None;
    }
    // Codex sets the OSC title to "<thread name> | <project directory>".
    // Only remove that exact suffix. Never split a user's title on arbitrary
    // pipes or accept a truncated match. Both forms must resolve uniquely.
    let undecorated = cwd
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| title.strip_suffix(name))
        .and_then(|prefix| prefix.strip_suffix(" | "))
        .filter(|name| {
            !name.is_empty()
                && !name.eq_ignore_ascii_case("codex")
                && !name.eq_ignore_ascii_case("terminal")
        });
    let index = read_regular(&root.join("session_index.jsonl"), 4 * 1024 * 1024)?;
    // Session renames append another entry for the same id.
    let mut titles = HashMap::new();
    for line in index.lines() {
        if let Ok(entry) = serde_json::from_str::<Entry>(line) {
            titles.insert(entry.id, entry.thread_name);
        }
    }
    let mut matches = titles.into_iter().filter_map(|(id, name)| {
        (name == title || Some(name.as_str()) == undecorated).then_some(id)
    });
    let id = matches.next()?;
    matches.next().is_none().then_some(id)
}

fn transcript(root: &Path, id: Uuid) -> Option<PathBuf> {
    if id.get_version_num() != 7 {
        return None;
    }
    let (seconds, _) = id.get_timestamp()?.to_unix();
    let day = DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0)?.date_naive();
    let suffix = format!("-{id}.jsonl");
    // Codex dates the rollout in local time. Check both sides of UTC midnight.
    let mut found = None;
    for date in [day, day.pred_opt()?, day.succ_opt()?] {
        let folder = root
            .join("sessions")
            .join(date.format("%Y/%m/%d").to_string());
        if folder.canonicalize().ok().as_ref() != Some(&folder) {
            continue;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with("rollout-") && name.ends_with(&suffix) {
                if found.is_some() {
                    return None;
                }
                found = Some(entry.path());
            }
        }
    }
    found
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    payload: Fields,
}

#[derive(Deserialize)]
struct Fields {
    #[serde(rename = "type")]
    event: Option<String>,
    id: Option<String>,
    cwd: Option<PathBuf>,
    last_agent_message: Option<String>,
}

fn verified_rollout(root: &Path, id: Uuid, cwd: &Path) -> Option<fs::File> {
    let mut file = open_regular(&transcript(root, id)?)?;
    let mut first = Vec::new();
    BufReader::new((&mut file).take(1024 * 1024))
        .read_until(b'\n', &mut first)
        .ok()?;
    let meta: Record = serde_json::from_slice(&first).ok()?;
    if meta.kind != "session_meta"
        || meta.payload.id.as_deref()? != id.to_string()
        || meta.payload.cwd.as_deref()? != cwd
    {
        return None;
    }
    Some(file)
}

fn recover(root: &Path, id: Uuid, cwd: &Path) -> Option<ArtifactTarget> {
    let mut file = verified_rollout(root, id, cwd)?;
    // Keep turn-specific links (including project outputs) strict. Only the
    // separate, session-scoped board lookup may span multiple turns.
    const LIMIT: u64 = 2 * 1024 * 1024;
    let offset = file.metadata().ok()?.len().saturating_sub(LIMIT);
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    file.take(LIMIT).read_to_end(&mut bytes).ok()?;
    for line in bytes.rsplit(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        let item: Record = serde_json::from_slice(line).ok()?;
        if item.kind != "event_msg" {
            continue;
        }
        match item.payload.event.as_deref()? {
            "task_complete" => {
                let reply = item.payload.last_agent_message?;
                return CodexArtifact::from_reply(id, &reply, Some(cwd))?.in_pane(id, cwd);
            }
            "task_started" | "turn_started" | "user_message" | "turn_aborted" | "error" => {
                return None;
            }
            _ => {}
        }
    }
    None
}

/// Backfill boards produced before Vibra kept a session index. This is
/// separate from a withheld link: a later text-only reply doesn't erase
/// previous designs. Never infer a board from tool calls or file dates.
pub(super) fn previous_frames(root: &Path, id: Uuid, cwd: &Path) -> Vec<ArtifactTarget> {
    let Some(mut file) = verified_rollout(root, id, cwd) else {
        return Vec::new();
    };
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut frames = Vec::new();
    let mut bytes = Vec::new();
    let Ok(metadata) = file.metadata() else {
        return frames;
    };
    let offset = metadata.len().saturating_sub(LIMIT);
    if file.seek(SeekFrom::Start(offset)).is_err()
        || file.take(LIMIT).read_to_end(&mut bytes).is_err()
    {
        return frames;
    }
    // A partial first line in a long rollout is not a standalone record.
    let start = if offset == 0 {
        0
    } else {
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |pos| pos + 1)
    };
    for line in bytes[start..].rsplit(|b| *b == b'\n') {
        if line.len() > 2 * 1024 * 1024
            || !std::str::from_utf8(line).is_ok_and(|s| s.contains("\"task_complete\""))
        {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Record>(line) else {
            continue;
        };
        if record.kind != "event_msg" || record.payload.event.as_deref() != Some("task_complete") {
            continue;
        }
        let Some(reply) = record.payload.last_agent_message else {
            continue;
        };
        let Some(batch) = CodexArtifact::from_reply(id, &reply, Some(cwd)) else {
            continue;
        };
        for frame in batch.frames(id, cwd).into_iter().rev() {
            if frame.thread_file()
                && !frames
                    .iter()
                    .any(|seen: &ArtifactTarget| seen.visual.title == frame.visual.title)
            {
                frames.push(frame);
                if frames.len() == crate::domain::chat::visualize::MAX_BOARD_FRAMES {
                    frames.reverse();
                    return frames;
                }
            }
        }
    }
    frames.reverse();
    frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::chat::visualize::Source;
    use serde_json::json;
    use std::os::unix::fs::symlink;

    const THREAD: &str = "019b5750-7c72-7777-8050-07645fda4e5b";

    struct Fixture {
        home: PathBuf,
        cwd: PathBuf,
        thread: Uuid,
        file: PathBuf,
        index: PathBuf,
        rollout: PathBuf,
        record: String,
    }

    impl Fixture {
        fn new() -> Self {
            let home = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("vibra-recover-{}", Uuid::new_v4()));
            let cwd = home.join("test project");
            let thread = Uuid::parse_str(THREAD).unwrap();
            let file = cwd.join(".build/visualize/day-night.html");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "<svg><animate/></svg>").unwrap();
            let index = home.join("session_index.jsonl");
            fs::write(
                &index,
                json!({"id":thread,"thread_name":"Landscape"}).to_string(),
            )
            .unwrap();
            let date =
                DateTime::from_timestamp(thread.get_timestamp().unwrap().to_unix().0 as i64, 0)
                    .unwrap()
                    .date_naive();
            let rollout = home
                .join("sessions")
                .join(date.pred_opt().unwrap().format("%Y/%m/%d").to_string())
                .join(format!("rollout-2025-12-25T23-00-00-{thread}.jsonl"));
            fs::create_dir_all(rollout.parent().unwrap()).unwrap();
            let reply = format!("\u{e200}visualize\u{e202}{}\u{e201}", json!({"path":file}));
            let meta = json!({"type":"session_meta","payload":{"id":thread,"cwd":cwd}});
            let complete = json!({"type":"event_msg","payload":{"type":"task_complete","last_agent_message":reply}});
            let record = format!("{meta}\n{complete}\n");
            fs::write(&rollout, &record).unwrap();
            Self {
                home,
                cwd,
                thread,
                file,
                index,
                rollout,
                record,
            }
        }

        fn get(&self) -> Option<ArtifactTarget> {
            let id = index_match(&self.home, "Landscape", &self.cwd)?;
            recover(&self.home, id, &self.cwd)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.home);
        }
    }

    #[test]
    fn open_artifact_restores_the_matching_board_after_an_interrupted_follow_up() {
        let f = Fixture::new();
        let directory = super::super::thread_root(&f.home, f.thread).unwrap();
        fs::create_dir_all(&directory).unwrap();
        for name in ["artifact-first.html", "artifact-gallery.html"] {
            fs::write(directory.join(name), "<p>Design</p>").unwrap();
        }
        let complete = json!({"type":"event_msg","payload":{
            "type":"task_complete",
            "last_agent_message":"::codex-inline-vis{file=\"artifact-first.html\"}\n\n::codex-inline-vis{file=\"artifact-gallery.html\"}",
        }});
        let title = "Landscape | test project";
        let boards = f.home.join("Boards");
        let lookup = |request: VisualLookup, id, title: &str| {
            request.resolve_at(&f.home, Some(&boards), id, title, &f.cwd)
        };
        let message = format!("{}{complete}\n", f.record);
        fs::write(&f.rollout, &message).unwrap();
        let last = f.get().unwrap();
        assert_eq!(
            lookup(VisualLookup::Artifact, None, title),
            Some(Recovered::Current(last.clone()))
        );
        let Some(Recovered::Board(board)) = lookup(VisualLookup::Board, None, title) else {
            panic!("The shortcut should find both frames");
        };
        assert_eq!(board.len(), 2);
        assert_eq!(board.last(), Some(&last));
        assert!(!boards.exists(), "title-based lookups must be read-only");
        for event in ["task_started", "turn_aborted", "error", "task_complete"] {
            let follow_up = json!({"type":"event_msg","payload":{"type":event,"last_agent_message":"Text only"}});
            fs::write(&f.rollout, format!("{message}{follow_up}\n")).unwrap();
            assert!(f.get().is_none(), "the latest turn has no current link");
            assert_eq!(
                lookup(VisualLookup::Artifact, None, title),
                Some(Recovered::Board(board.clone()))
            );
        }
        // An explicit identity always takes priority over the pane title.
        let other = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5a").unwrap();
        assert!(lookup(VisualLookup::Artifact, Some(other), title).is_none());
        for wrong in [
            "Landscape | another project",
            "Landsc… | test project",
            "Landscape | test",
        ] {
            assert!(lookup(VisualLookup::Artifact, None, wrong).is_none());
        }
        let key = SessionBoard::new(AgentKind::Codex, f.thread, f.cwd.clone()).unwrap();
        let path = boards.join(key.filename());
        assert_eq!(key.load_at(&path, Some(&f.home)), board);
        // Once indexed, the board survives a rollout tail with no visual.
        fs::write(
            &f.rollout,
            format!("{}\n", f.record.lines().next().unwrap()),
        )
        .unwrap();
        assert_eq!(
            lookup(VisualLookup::Artifact, None, title),
            Some(Recovered::Board(board.clone()))
        );
        assert_eq!(
            lookup(VisualLookup::Artifact, Some(f.thread), "Codex"),
            Some(Recovered::Board(board.clone()))
        );
        fs::remove_file(directory.join("artifact-gallery.html")).unwrap();
        assert_eq!(
            lookup(VisualLookup::Artifact, None, title),
            Some(Recovered::Board(vec![board[0].clone()]))
        );
        // A conflicting literal title must not select the wrong session.
        let other_entry = json!({"id":other,"thread_name":title});
        let original = fs::read_to_string(&f.index).unwrap();
        fs::write(&f.index, format!("{original}\n{other_entry}")).unwrap();
        assert!(lookup(VisualLookup::Artifact, None, title).is_none());
    }

    #[test]
    fn a_project_output_cannot_be_resurrected_from_an_unrelated_turn() {
        let f = Fixture::new();
        let request = || {
            VisualLookup::Artifact.resolve_at(
                &f.home,
                None,
                None,
                "Landscape | test project",
                &f.cwd,
            )
        };
        assert!(
            matches!(request(), Some(Recovered::Current(ArtifactTarget {visual, ..})) if visual.source == Source::TerminalProject(f.file.clone()))
        );
        let interrupted = json!({"type":"event_msg","payload":{"type":"turn_aborted"}});
        fs::write(&f.rollout, format!("{}{interrupted}\n", f.record)).unwrap();
        assert!(request().is_none());
    }

    #[test]
    fn legacy_resume_keeps_the_verified_reference_when_the_transcript_grows() {
        use super::super::{SessionBoard, thread_root};
        use crate::domain::agents::AgentKind;
        let f = Fixture::new();
        let directory = thread_root(&f.home, f.thread).unwrap();
        fs::create_dir_all(&directory).unwrap();
        let name = "artifact-gallery.html";
        let original = directory.join(name);
        fs::write(&original, "<p>Original</p>").unwrap();
        fs::write(directory.join("artifact-unpublished.html"), "Ignore").unwrap();
        let complete = json!({"type":"event_msg","payload":{
            "type":"task_complete",
            "last_agent_message":format!("::codex-inline-vis{{file=\"{name}\"}}"),
        }});
        fs::write(&f.rollout, format!("{}{complete}\n", f.record)).unwrap();
        let key = SessionBoard::new(AgentKind::Codex, f.thread, f.cwd.clone()).unwrap();
        let path = f.home.join("Boards/board.json");
        let by_title = VisualLookup::Board
            .resolve_at(&f.home, None, None, "Landscape", &f.cwd)
            .unwrap();
        assert!(!path.exists());
        assert!(
            VisualLookup::Board
                .resolve_at(&f.home, None, None, "Landscape", &f.home)
                .is_none()
        );
        let duplicate = json!({"id":Uuid::new_v4(),"thread_name":"Landscape"});
        let entry = fs::read_to_string(&f.index).unwrap();
        fs::write(&f.index, format!("{entry}\n{duplicate}")).unwrap();
        assert!(
            VisualLookup::Board
                .resolve_at(&f.home, None, None, "Landscape", &f.cwd)
                .is_none()
        );
        let restore = || key.load_at(&path, Some(&f.home));
        let board = restore();
        assert_eq!(by_title, Recovered::Board(board.clone()));
        assert_eq!(board.len(), 1);
        assert_eq!(board[0].visual.source, Source::File(name.into()));
        let index = fs::read_to_string(&path).unwrap();
        assert!(index.contains(name));
        assert!(!index.contains("Original") && !index.contains("unpublished"));
        // The transcript may no longer contain a reference in its recent tail.
        fs::write(&f.rollout, &f.record).unwrap();
        assert_eq!(restore(), board);
        fs::remove_file(original).unwrap();
        assert!(restore().is_empty());
    }

    #[test]
    fn resume_collects_distinct_thread_frames_even_after_a_text_only_turn() {
        let f = Fixture::new();
        let event = |kind: &str, text: &str| json!({"type":"event_msg","payload":{"type":kind,"last_agent_message":text}});
        let first = r#"::codex-inline-vis{file="artifact-first.html"}"#;
        let second = r#"::codex-inline-vis{file="artifact-second.html"}"#;
        let skipped = r#"::codex-inline-vis{file="artifact-skipped.html"}"#;
        let mut log = f.record.clone(); // Includes a project output, never a saved board.
        for item in [
            event("task_complete", &format!("{first}\n\n{second}")),
            event("task_complete", first),
            event("task_complete", "Finished."),
            event("turn_aborted", skipped),
            event("user_message", skipped),
            json!({"type":"response_item","payload":{"type":"task_complete","last_agent_message":skipped}}),
        ] {
            log.push_str(&format!("{item}\n"));
        }
        fs::write(&f.rollout, &log).unwrap();
        let board = previous_frames(&f.home, f.thread, &f.cwd);
        assert_eq!(board.len(), 2);
        assert_eq!(
            board[0].visual.source,
            Source::File("artifact-second.html".into())
        );
        assert_eq!(
            board[1].visual.source,
            Source::File("artifact-first.html".into())
        );
        assert!(board.iter().all(|t| t.thread == Some(f.thread)));
        assert!(f.get().is_none(), "a withheld link is still turn-specific");
        assert!(previous_frames(&f.home, f.thread, &f.home).is_empty());
        fs::write(
            &f.rollout,
            log.replacen(THREAD, &Uuid::new_v4().to_string(), 1),
        )
        .unwrap();
        assert!(previous_frames(&f.home, f.thread, &f.cwd).is_empty());
    }

    #[test]
    fn exact_title_and_project_recover_the_final_fragment_even_across_midnight() {
        let f = Fixture::new();
        fs::write(f.file.with_file_name("newer.html"), "wrong").unwrap();
        let target = f.get().unwrap();
        assert_eq!(target.thread, Some(f.thread));
        assert_eq!(
            target.visual.source,
            Source::TerminalProject(f.file.clone())
        );
        let loaded = super::super::load(target.visual.source, target.thread).unwrap();
        assert_eq!(loaded.fragment.as_ref(), "<svg><animate/></svg>");
        assert!(recover(&f.home, f.thread, &f.home).is_none());
        assert!(index_match(&f.home, "Landscap…", &f.cwd).is_none());
        let entry = fs::read_to_string(&f.index).unwrap();
        fs::write(
            &f.index,
            format!(
                "{entry}\n{}",
                json!({"id":"019b5750-7c72-7777-8050-07645fda4e5a","thread_name":"Landscape"})
            ),
        )
        .unwrap();
        assert!(f.get().is_none());
        fs::write(
            &f.index,
            format!(
                "{entry}\n{}",
                json!({"id":f.thread,"thread_name":"Renamed"})
            ),
        )
        .unwrap();
        assert!(f.get().is_none());
        assert_eq!(index_match(&f.home, "Renamed", &f.cwd), Some(f.thread));
    }

    #[test]
    fn new_turns_and_mismatched_session_metadata_never_return_an_old_preview() {
        let f = Fixture::new();
        for kind in [
            "turn_aborted",
            "task_started",
            "user_message",
            "task_complete",
        ] {
            let event = json!({"type":"event_msg","payload":{"type":kind,"last_agent_message":"No visualization"}});
            fs::write(&f.rollout, format!("{}{event}\n", f.record)).unwrap();
            assert!(f.get().is_none(), "{kind}");
        }
        fs::write(
            &f.rollout,
            f.record.replace(THREAD, &Uuid::new_v4().to_string()),
        )
        .unwrap();
        assert!(f.get().is_none());
        fs::write(&f.rollout, &f.record).unwrap();
        let other = f
            .rollout
            .with_file_name(format!("rollout-other-{}.jsonl", f.thread));
        fs::copy(&f.rollout, &other).unwrap();
        assert!(f.get().is_none());
        fs::remove_file(&f.rollout).unwrap();
        fs::rename(&other, f.home.join("outside")).unwrap();
        symlink(f.home.join("outside"), &f.rollout).unwrap();
        assert!(f.get().is_none());
    }

    #[test]
    fn project_fragments_must_be_regular_and_local_at_the_time_of_opening() {
        let f = Fixture::new();
        let target = f.get().unwrap();
        let open = || super::super::load(target.visual.source.clone(), target.thread);
        fs::remove_file(&f.file).unwrap();
        assert!(open().is_none());
        let outside = f.home.join("outside.html");
        fs::write(&outside, "<svg/>").unwrap();
        symlink(&outside, &f.file).unwrap();
        assert!(open().is_none());
        fs::remove_file(&f.file).unwrap();
        fs::hard_link(&outside, &f.file).unwrap();
        assert!(open().is_none());
        fs::remove_file(&f.file).unwrap();
        fs::remove_dir(f.file.parent().unwrap()).unwrap();
        fs::write(f.home.join("day-night.html"), "<svg/>").unwrap();
        symlink(&f.home, f.file.parent().unwrap()).unwrap();
        assert!(open().is_none());
    }
}
