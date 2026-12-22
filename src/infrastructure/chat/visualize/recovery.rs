//! Recover a withheld link on an explicit click. A resumed TUI has no
//! SessionStart hook until its next prompt. Only the local thread identified
//! by this pane may supply a result, never the newest HTML file in a folder.
use super::{ArtifactTarget, CodexArtifact, home, open_regular, read_regular};
use crate::infrastructure::terminal_support::codex_resume_id;
use chrono::DateTime;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub fn recover_terminal_result(
    session: Option<Uuid>,
    pid: u32,
    title: &str,
    cwd: &Path,
) -> Option<ArtifactTarget> {
    let root = home()?.canonicalize().ok()?;
    let id = session
        .or_else(|| codex_resume_id(pid))
        .or_else(|| index_match(&root, title))?;
    recover(&root, id, cwd)
}

fn index_match(root: &Path, title: &str) -> Option<Uuid> {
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
    let index = read_regular(&root.join("session_index.jsonl"), 4 * 1024 * 1024)?;
    // Session renames append another entry for the same id.
    let mut titles = HashMap::new();
    for line in index.lines() {
        if let Ok(entry) = serde_json::from_str::<Entry>(line) {
            titles.insert(entry.id, entry.thread_name);
        }
    }
    let mut matches = titles
        .into_iter()
        .filter_map(|(id, name)| (name == title).then_some(id));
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

fn recover(root: &Path, id: Uuid, cwd: &Path) -> Option<ArtifactTarget> {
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
    // Parse only the last completed turn. A later prompt, cancellation, or
    // non-visual reply must never open a visual from a previous turn.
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
            let id = index_match(&self.home, "Landscape")?;
            recover(&self.home, id, &self.cwd)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.home);
        }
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
        assert!(index_match(&f.home, "Landscap…").is_none());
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
        assert_eq!(index_match(&f.home, "Renamed"), Some(f.thread));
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
