//! A session follows the newest complete revision unless the user has
//! selected an older one. Neither file reads nor UI state live here.
use crate::{
    domain::chat::visualize::Source,
    infrastructure::{
        chat::visualize::{ArtifactTarget, Document},
        clock::unix_now,
    },
};
use std::{collections::VecDeque, sync::Arc};

const MAX_REVISIONS: usize = 12;
const MAX_HISTORY_BYTES: usize = 6 * 1024 * 1024;

pub(super) struct Revision {
    pub number: u64,
    pub created: u64,
    pub target: ArtifactTarget,
    pub document: Arc<Document>,
}

#[derive(Default)]
pub(super) struct History {
    revisions: VecDeque<Revision>,
    pinned: Option<u64>,
}

impl History {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Revision> {
        self.revisions.iter()
    }

    pub fn latest(&self) -> Option<&Revision> {
        self.revisions.front()
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some()
    }

    pub fn selected(&self) -> Option<&Revision> {
        match self.pinned {
            Some(number) => self.iter().find(|r| r.number == number),
            None => self.latest(),
        }
    }

    /// Returns whether the displayed revision changed.
    pub fn select(&mut self, number: u64) -> bool {
        let Some(index) = self.revisions.iter().position(|r| r.number == number) else {
            return false;
        };
        let before = self.pinned;
        self.pinned = (index != 0).then_some(number);
        self.pinned != before
    }

    /// An inline chat card is immutable. A file can change even when the
    /// path is identical, so opening a file always needs a fresh read.
    pub fn open_card(&mut self, target: &ArtifactTarget) -> bool {
        self.pinned = None;
        if !matches!(target.visual.source, Source::Inline(_)) {
            return false;
        }
        let Some(index) = self
            .revisions
            .iter()
            .position(|r| r.target.same_file(target))
        else {
            return false;
        };
        self.pinned = (index != 0).then_some(self.revisions[index].number);
        true
    }

    /// A file watch, tool hook and final reply can report the same edit.
    /// Refresh the display only if the user is following a new revision.
    pub fn publish(&mut self, target: ArtifactTarget, document: Arc<Document>) -> bool {
        if let Some(latest) = self.latest()
            && latest.target.same_file(&target)
            && latest.document.fragment == document.fragment
        {
            return false;
        }
        let number = self.latest().map_or(1, |r| r.number + 1);
        self.revisions.push_front(Revision {
            number,
            created: unix_now(),
            target,
            document,
        });
        let mut bytes: usize = self.iter().map(|r| r.document.fragment.len()).sum();
        while self.revisions.len() > MAX_REVISIONS || bytes > MAX_HISTORY_BYTES {
            // Both limits fit at least two documents. Evict the next
            // oldest when the user is still reading the oldest one.
            let last = self.revisions.len() - 1;
            let keep = self.pinned == Some(self.revisions[last].number);
            let old = self.revisions.remove(last - usize::from(keep)).unwrap();
            bytes -= old.document.fragment.len();
        }
        !self.is_pinned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::chat::visualize;
    use std::path::PathBuf;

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
