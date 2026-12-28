//! Codex stores Visualize fragments in a dated directory for each thread.
//! Generated links are rooted there. The terminal hook can additionally
//! identify a fragment in the per-thread work directory or a checked output
//! folder of the current project. A user-selected file is a separate source.
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::DateTime;
use uuid::Uuid;

use super::catalog;
use crate::domain::chat::visualize::{MAX_BYTES, Source};

pub(crate) mod authoring;
mod document;
mod native;
mod recovery;
mod reference_image;
mod saved;
mod terminal;
mod watch;
pub use document::{BoardFrame, Document, Theme};
pub use native::{FollowUp, Signal, Surface};
pub(crate) use native::{MenuEntry, artifact_menu};
pub(crate) use recovery::{Recovered, VisualLookup};
pub use reference_image::image_fragment;
pub(crate) use saved::SessionBoard;
pub use terminal::{ArtifactTarget, CodexArtifact};
pub(crate) use watch::watch_thread_file;

pub fn home() -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new();
    catalog::codex_home(dirs.as_ref().map(|d| d.home_dir()))
}

/// A single open with no symlinks in *any* path component, including the
/// thread directory. Check the descriptor, not a previous stat of the name.
fn open_regular(path: &Path) -> Option<fs::File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    (metadata.is_file() && metadata.nlink() == 1).then_some(file)
}

fn read_regular(path: &Path, limit: usize) -> Option<String> {
    let file = open_regular(path)?;
    if file.metadata().ok()?.len() > limit as u64 {
        return None;
    }
    let mut source = String::new();
    file.take(limit as u64 + 1)
        .read_to_string(&mut source)
        .ok()?;
    (source.len() <= limit && !source.contains('\0')).then_some(source)
}

fn thread_root(home: &Path, thread: Uuid) -> Option<PathBuf> {
    if thread.get_version_num() != 7 {
        return None;
    }
    let (secs, nanos) = thread.get_timestamp()?.to_unix();
    let created = DateTime::from_timestamp(i64::try_from(secs).ok()?, nanos)?;
    Some(
        home.join("visualizations")
            .join(created.format("%Y/%m/%d").to_string())
            .join(thread.to_string()),
    )
}

/// An explicit task work directory for the Visualize skill when its native
/// thread directory was not granted. No permissions or directories are created
/// by the hook. A host-provided path must never depend on the project CWD.
pub(crate) fn work_directory(thread: Uuid) -> Option<PathBuf> {
    if thread.get_version_num() != 7 {
        return None;
    }
    Some(
        directories::BaseDirs::new()?
            .home_dir()
            .join(".vibra/agent-work")
            .join(thread.to_string())
            .join("work"),
    )
}

fn valid_stem(leaf: &str) -> Option<&str> {
    let stem = leaf.strip_suffix(".html")?;
    if stem.is_empty()
        || stem.len() > 200
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    Some(stem)
}

fn native_path(home: &Path, thread: Uuid, name: &str) -> Option<PathBuf> {
    let leaf = name.rsplit('/').next()?;
    valid_stem(leaf)?;
    let real_home = home.canonicalize().ok()?;
    let file = thread_root(&real_home, thread)?.join(leaf);
    if name != leaf
        && file.as_os_str() != name
        && thread_root(home, thread)?.join(leaf).as_os_str() != name
    {
        return None;
    }
    Some(file)
}

fn fragment(home: &Path, thread: Uuid, name: &str) -> Option<String> {
    read_regular(&native_path(home, thread, name)?, MAX_BYTES)
}

fn selected_fragment(path: &Path) -> Option<String> {
    if !path.is_absolute()
        || !path.extension()?.eq_ignore_ascii_case("html")
        || path
            .parent()?
            .file_name()
            .is_some_and(|name| name == ".codex-viewers")
    {
        return None;
    }
    // macOS can return an alias for the parent (/tmp, for example).
    // Keep the leaf as selected, and open it exactly once without following links.
    let file = path.parent()?.canonicalize().ok()?.join(path.file_name()?);
    read_regular(&file, MAX_BYTES)
}

fn version(key: &str) -> Option<[u32; 3]> {
    let mut parts = key.split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(result)
}

fn installed(home: &Path) -> Option<PathBuf> {
    let mut choices = Vec::new();
    for channel in [
        "openai-curated-remote",
        "openai-primary-runtime",
        "openai-bundled",
    ] {
        let versions = home.join("plugins/cache").join(channel).join("visualize");
        let Ok(iter) = fs::read_dir(versions) else {
            continue;
        };
        for entry in iter.take(48).flatten() {
            if let Some(v) = entry.file_name().to_str().and_then(version) {
                choices.push((v, entry.path().join("skills/visualize")));
            }
        }
    }
    choices.sort_by_key(|choice| std::cmp::Reverse(choice.0));
    choices.into_iter().map(|(_, path)| path).find(|path| {
        read_regular(&path.join("SKILL.md"), 128 * 1024).is_some_and(|header| {
            header
                .lines()
                .take(8)
                .any(|s| s.trim() == "name: visualize")
        })
    })
}

pub(super) fn skill_path() -> Option<PathBuf> {
    let home = home()?.canonicalize().ok()?;
    Some(installed(&home)?.join("SKILL.md"))
}

/// Load text assets from the user's installation, without executing the
/// plugin's scripts on the host or copying the plugin into the app bundle.
fn kit(home: Option<&Path>) -> Option<(String, String)> {
    let assets = installed(&home?.canonicalize().ok()?)?.join("assets");
    let style = read_regular(&assets.join("visualize.css"), 256 * 1024)?;
    let runtime = read_regular(&assets.join("visualize.html"), 256 * 1024)?;
    runtime.contains(document::SLOT).then_some((style, runtime))
}

pub fn load(source: Source, thread: Option<Uuid>) -> Option<Arc<Document>> {
    let home = home();
    let text = match source {
        Source::Inline(html) => html,
        Source::Chart(json) => return Document::chart(&json).map(Arc::new),
        Source::File(name) => fragment(home.as_deref()?, thread?, &name)?.into(),
        Source::TerminalWork(name) => {
            valid_stem(&name)?;
            read_regular(&work_directory(thread?)?.join(name), MAX_BYTES)?.into()
        }
        Source::TerminalProject(path) => {
            valid_stem(path.file_name()?.to_str()?)?;
            read_regular(&path, MAX_BYTES)?.into()
        }
        Source::Selected(path) => selected_fragment(&path)?.into(),
    };
    Document::new(text, kit(home.as_deref())).map(Arc::new)
}

#[cfg(test)]
mod tests;
