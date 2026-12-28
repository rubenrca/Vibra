//! Follow just the validated thread file behind a visible artifact. Watching
//! its parent also handles editors that atomically replace the file inode.
use super::{ArtifactTarget, Source, home, native_path, open_regular, valid_stem, work_directory};
use async_channel::Sender;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};

fn path(target: &ArtifactTarget) -> Option<PathBuf> {
    let thread = target.thread?;
    match &target.visual.source {
        Source::File(name) => native_path(&home()?, thread, name),
        Source::TerminalWork(name) => {
            valid_stem(name)?;
            Some(work_directory(thread)?.join(name))
        }
        Source::Inline(_) | Source::Chart(_) | Source::Selected(_) | Source::TerminalProject(_) => {
            None
        }
    }
}

fn touches(file: &Path, event: &Event) -> bool {
    event.need_rescan()
        || (!matches!(event.kind, EventKind::Access(_))
            && event.paths.iter().any(|changed| changed == file))
}

// Called on the background executor. The receiver dropping cancels the
// observer. Events are hints only. Loading still validates the opened file.
pub(crate) async fn watch_thread_file(target: ArtifactTarget, events: Sender<()>) {
    let Some(file) = path(&target) else { return };
    if open_regular(&file).is_none() {
        return;
    }
    let Some(parent) = file.parent().map(Path::to_owned) else {
        return;
    };
    let notify = events.clone();
    let Ok(mut watcher) = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_ok_and(|event| touches(&file, &event)) {
            let _ = notify.try_send(());
        }
    }) else {
        return;
    };
    if watcher.watch(&parent, RecursiveMode::NonRecursive).is_ok() {
        // Close the gap between the first load and registration, including
        // edits made while the tab was in the background.
        let _ = events.try_send(());
        events.closed().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::chat::visualize::Visual;
    use notify::event::{ModifyKind, RenameMode};

    #[test]
    fn atomic_replacement_matches_only_the_open_artifact() {
        let file = Path::new("/work/artifact-card.html");
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path("/work/temp.html".into())
            .add_path(file.to_owned());
        assert!(touches(file, &rename));
        assert!(!touches(Path::new("/work/artifact-other.html"), &rename));
    }

    #[test]
    fn a_file_picker_project_output_or_invalid_name_never_starts_a_watch() {
        let thread = uuid::Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
        for source in [
            Source::Selected("/tmp/demo.html".into()),
            Source::TerminalProject("/project/work/demo.html".into()),
            Source::TerminalWork("../demo.html".into()),
            Source::File("/tmp/demo.html".into()),
            Source::Inline("<svg/>".into()),
        ] {
            assert!(
                path(&ArtifactTarget {
                    thread: Some(thread),
                    visual: Visual {
                        source,
                        title: "Demo".into(),
                        canvas: false,
                        wide: false
                    }
                })
                .is_none()
            );
        }
    }
}
