//! A session follows the newest complete revision unless the user has
//! selected an older one. Neither file reads nor UI state live here.
use crate::infrastructure::{
    chat::visualize::{ArtifactTarget, Document},
    clock::unix_now,
};
use std::{collections::VecDeque, sync::Arc};

const MAX_REVISIONS: usize = crate::domain::chat::visualize::MAX_BOARD_FRAMES;
const MAX_HISTORY_BYTES: usize = 6 * 1024 * 1024;

pub(super) struct Revision {
    pub number: u64,
    /// Stable across edits that keep the same frame name.
    pub frame: u64,
    pub created: u64,
    pub target: ArtifactTarget,
    pub document: Arc<Document>,
}

#[derive(Default)]
pub(super) struct History {
    revisions: VecDeque<Revision>,
    pinned: Option<u64>,
    focused: Option<u64>,
}

impl History {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Revision> {
        self.revisions.iter()
    }

    pub fn latest(&self) -> Option<&Revision> {
        self.revisions.front()
    }

    pub fn current(&self) -> Option<&Revision> {
        self.focused
            .and_then(|id| self.iter().find(|r| r.frame == id))
            .or_else(|| self.latest())
    }

    /// One surface per design, in creation order. A pinned older revision
    /// replaces only its own frame on the board.
    pub fn frames(&self) -> Vec<&Revision> {
        let mut frames = Vec::new();
        for revision in self.selected().into_iter().chain(self.iter()) {
            if !frames.iter().any(|r: &&Revision| r.frame == revision.frame) {
                frames.push(revision);
            }
        }
        frames.sort_by_key(|r| r.frame);
        frames
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some()
    }

    /// Follow the latest file for each frame while the canvas is visible.
    /// A pin changes what is presented, never which file receives edits.
    pub fn live_files(&self) -> impl Iterator<Item = &ArtifactTarget> {
        let mut seen = std::collections::HashSet::new();
        self.iter().filter_map(move |r| {
            (seen.insert(r.frame) && r.target.thread.is_some() && r.target.thread_file())
                .then_some(&r.target)
        })
    }

    pub fn selected(&self) -> Option<&Revision> {
        match self.pinned {
            Some(number) => self.iter().find(|r| r.number == number),
            None => self.current(),
        }
    }

    /// Returns whether the displayed revision changed.
    pub fn select(&mut self, number: u64) -> bool {
        let Some(index) = self.revisions.iter().position(|r| r.number == number) else {
            return false;
        };
        let before = self.selected().map(|r| r.number);
        let frame = self.revisions[index].frame;
        self.focused = Some(frame);
        self.pinned = self
            .revisions
            .iter()
            .take(index)
            .any(|r| r.frame == frame)
            .then_some(number);
        before != Some(number)
    }

    /// An inline chat card is immutable. A file can change even when the
    /// path is identical, so opening a file always needs a fresh read.
    pub fn open_card(&mut self, target: &ArtifactTarget) -> bool {
        if !target.visual.source.embedded() {
            self.pinned = None;
            self.focused = None;
            return false;
        }
        let number = self
            .revisions
            .iter()
            .find(|r| r.target.visual.title == target.visual.title && r.target.same_file(target))
            .map(|r| r.number);
        let Some(number) = number else {
            self.pinned = None;
            self.focused = None;
            return false;
        };
        self.select(number);
        true
    }

    /// A file watch, tool hook and final reply can report the same edit.
    /// Refresh the display only if the user is following a new revision.
    pub fn publish(&mut self, target: ArtifactTarget, document: Arc<Document>) -> bool {
        let previous = self
            .iter()
            .find(|r| r.target.visual.title == target.visual.title);
        if let Some(latest) = previous
            && latest.target.same_file(&target)
            && latest.document.fragment == document.fragment
        {
            return false;
        }
        let number = self.latest().map_or(1, |r| r.number + 1);
        let frame = previous.map_or(number, |r| r.frame);
        let before = self.selected().map(|r| r.number);
        self.revisions.push_front(Revision {
            number,
            frame,
            created: unix_now(),
            target,
            document,
        });
        let mut bytes: usize = self.iter().map(|r| r.document.fragment.len()).sum();
        while self.revisions.len() > MAX_REVISIONS || bytes > MAX_HISTORY_BYTES {
            // Drop superseded versions before removing another design.
            // Keep the pin *and* its latest version, otherwise the banner
            // could try to navigate to an unrelated frame after eviction.
            let current = self.current().map(|r| r.number);
            let candidates = (1..self.revisions.len()).rev().filter(|&i| {
                let number = Some(self.revisions[i].number);
                number != self.pinned && number != current
            });
            let index = candidates
                .clone()
                .find(|&i| {
                    self.iter()
                        .take(i)
                        .any(|r| r.frame == self.revisions[i].frame)
                })
                .or_else(|| candidates.into_iter().next())
                .unwrap();
            let old = self.revisions.remove(index).unwrap();
            bytes -= old.document.fragment.len();
        }
        self.selected().map(|r| r.number) != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::chat::visualize::Source;
    use crate::infrastructure::chat::visualize;
    use std::path::PathBuf;

    #[test]
    fn file_observers_follow_all_frames_but_only_their_current_thread_sources() {
        let mut history = History::default();
        let thread = Some(uuid::Uuid::new_v4());
        let mut file = |name: &str, source: Source| {
            let mut target = super::super::tests::target("Draft");
            let doc = visualize::load(target.visual.source.clone(), None).unwrap();
            target.thread = thread;
            target.visual.title = name.into();
            target.visual.source = source;
            history.publish(target, doc);
        };
        file("Page", Source::File("first.html".into()));
        file("Menu", Source::TerminalWork("menu.html".into()));
        file("Page", Source::File("second.html".into()));
        file("Image", Source::Inline("image".into()));
        history.select(1);
        let tracks = history
            .live_files()
            .map(|t| t.visual.source.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            tracks,
            [
                Source::File("second.html".into()),
                Source::TerminalWork("menu.html".into())
            ]
        );
    }

    #[test]
    fn named_frames_keep_independent_versions_and_survive_overflow() {
        let mut history = History::default();
        let add = |history: &mut History, name: &str, revision: &str| {
            let mut target = super::super::tests::target(revision);
            target.visual.title = name.into();
            let doc = visualize::load(target.visual.source.clone(), None).unwrap();
            history.publish(target, doc);
        };
        add(&mut history, "Home", "draft");
        add(&mut history, "Menu", "draft");
        add(&mut history, "Home", "polish");
        add(&mut history, "Menu", "draft");
        assert_eq!(history.iter().len(), 3);
        assert_eq!(history.selected().unwrap().number, 3);
        history.select(1);
        for i in 0..25 {
            add(&mut history, "Menu", &i.to_string());
        }
        let selected: Vec<_> = history
            .frames()
            .iter()
            .map(|r| (r.frame, r.number))
            .collect();
        assert_eq!(selected, [(1, 1), (2, 28)]);
        assert_eq!(history.current().unwrap().number, 3);
        assert!(history.select(3));
        assert!(!history.is_pinned());
        add(&mut history, "Home", "final");
        assert_eq!(history.selected().unwrap().number, 29);
        assert_eq!(history.frames().len(), 2);
        history.select(3);
        for n in 0..MAX_REVISIONS {
            add(&mut history, &format!("Other {n}"), "Draft");
        }
        assert_eq!(history.selected().unwrap().number, 3);
        assert_eq!(history.current().unwrap().number, 29);
    }

    #[test]
    fn versions_deduplicate_tool_and_stop_and_preserve_a_pinned_snapshot() {
        let mut history = History::default();
        let file = ArtifactTarget::selected(PathBuf::from("/tmp/example.html"));
        for n in 1..=20 {
            let doc = visualize::load(Source::Inline(format!("Version {n}").into()), None).unwrap();
            for _ in 0..2 {
                history.publish(file.clone(), doc.clone());
            }
            if n == 2 {
                history.select(1);
            }
            assert_eq!(history.selected().unwrap().number, 1);
            assert_eq!(history.revisions.front().unwrap().number, n);
        }
        assert_eq!(history.revisions.len(), MAX_REVISIONS);
        assert_eq!(
            history.selected().unwrap().document.fragment.as_ref(),
            "Version 1"
        );
        history.select(20);
        assert_eq!(history.pinned, None);
        assert_eq!(
            history.selected().unwrap().document.fragment.as_ref(),
            "Version 20"
        );
        for n in 21..=31 {
            let doc = visualize::load(
                Source::Inline(format!("{n}{}", "X".repeat(900_000)).into()),
                None,
            )
            .unwrap();
            history.publish(file.clone(), doc);
        }
        assert!(
            history
                .revisions
                .iter()
                .map(|r| r.document.fragment.len())
                .sum::<usize>()
                <= MAX_HISTORY_BYTES
        );
        assert_eq!(history.selected().unwrap().number, 31);
    }
}
