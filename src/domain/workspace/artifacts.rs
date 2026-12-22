//! A canvas is a regular layout leaf while its originating session is live.
//! No HTML, file capabilities or placeholder shells belong in workspace.json.
use super::*;
use std::borrow::Cow;
use uuid::Uuid;

impl WorkspaceSnapshot {
    /// Insert immediately after the originating tab, even if the user has
    /// since switched projects or rearranged the originating pane.
    pub fn open_artifact_tab(&mut self, owner: Uuid, title: &str, reveal: bool) -> Option<Uuid> {
        for project in &mut self.projects {
            for workspace in project.workspaces.iter_mut().flatten() {
                let Some(index) = workspace
                    .tabs
                    .iter()
                    .position(|tab| tab.layout.contains_terminal(owner))
                else {
                    continue;
                };
                let source = workspace.tabs[index]
                    .sessions
                    .iter()
                    .find(|s| s.id == owner)?;
                if source.artifact_owner.is_some() {
                    return None;
                }
                let mut session = SessionSnapshot::new(source.working_directory.clone());
                let id = session.id;
                session.artifact_owner = Some(owner);
                session.title = clipped_title(title, MAX_SESSION_TITLE_CHARS)
                    .unwrap_or_else(|| "Artifact".into());
                let tab = TabSnapshot::with_session(session);
                if let Some(review) = &mut workspace.review_tab_index
                    && *review > index
                {
                    *review += 1;
                }
                if reveal {
                    workspace.selected_tab_id = Some(tab.id);
                    project.selected_workspace_id = Some(workspace.id);
                    project.collapsed = false;
                    self.selected_project_id = Some(project.id);
                }
                workspace.tabs.insert(index + 1, tab);
                return Some(id);
            }
        }
        None
    }

    /// Remove just the matching leaves without selecting them first. This
    /// also handles a background agent ending while another tab is active.
    pub fn remove_artifacts(&mut self, remove: impl Fn(Uuid) -> bool) -> bool {
        let mut changed = false;
        for workspace in self
            .projects
            .iter_mut()
            .flat_map(|p| p.workspaces.iter_mut().flatten())
        {
            for index in (0..workspace.tabs.len()).rev() {
                let tab = &mut workspace.tabs[index];
                let mut fallback = None;
                let mut removed = Vec::new();
                tab.sessions.retain(|session| {
                    if let Some(owner) = session.artifact_owner
                        && remove(session.id)
                    {
                        removed.push(session.id);
                        if tab.selected_session_id == Some(session.id) {
                            fallback = Some(owner);
                        }
                        false
                    } else {
                        true
                    }
                });
                if removed.is_empty() {
                    continue;
                }
                changed = true;
                if tab.sessions.is_empty() {
                    let selected = workspace.selected_tab_id == Some(tab.id);
                    workspace.remove_tab(index);
                    if selected {
                        workspace.selected_tab_id = workspace
                            .tabs
                            .iter()
                            .find(|t| fallback.is_some_and(|id| t.layout.contains_terminal(id)))
                            .or_else(|| workspace.tabs.get(index.saturating_sub(1)))
                            .map(|t| t.id);
                    }
                    continue;
                }
                for id in removed {
                    if let Some(layout) = tab.layout.removing_terminal(id) {
                        tab.layout = layout;
                    }
                }
                if let Some(owner) = fallback {
                    tab.selected_session_id = Some(owner)
                        .filter(|id| tab.layout.contains_terminal(*id))
                        .or_else(|| tab.layout.terminal_ids().first().copied());
                }
            }
        }
        if changed {
            self.normalize();
        }
        changed
    }

    pub fn for_storage(&self) -> Cow<'_, Self> {
        if !self.terminal_sessions().any(|s| s.artifact_owner.is_some()) {
            return Cow::Borrowed(self);
        }
        let mut clean = self.clone();
        clean.remove_artifacts(|_| true);
        Cow::Owned(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn artifact_tabs_follow_the_owner_across_projects_and_preserve_review_order() {
        use WorkspaceTabId::{Review, Terminal};
        let mut snapshot = WorkspaceSnapshot::default();
        snapshot.create_workspace(Path::new("/tmp/first"));
        let project = snapshot.selected_project_id.unwrap();
        let owner = snapshot.selected_session().unwrap().id;
        let first = snapshot.selected_tab().unwrap().id;
        let (second, _) = snapshot.open_tab_in_project(project, false).unwrap();
        assert!(snapshot.move_workspace_tab(Review, Some(Terminal(second)), true));
        snapshot.create_workspace(Path::new("/tmp/second"));
        let other = snapshot.selected_session().unwrap().id;
        let saved = snapshot.clone();
        let hidden = snapshot
            .open_artifact_tab(owner, "Background", false)
            .unwrap();
        assert_eq!(snapshot.selected_session().unwrap().id, other);
        assert_eq!(snapshot.selected_project_id, saved.selected_project_id);
        assert_eq!(*snapshot.for_storage(), saved);
        assert!(snapshot.remove_artifacts(|candidate| candidate == hidden));
        assert_eq!(snapshot, saved);
        let id = snapshot.open_artifact_tab(owner, "Chart", true).unwrap();
        assert_eq!(snapshot.selected_project_id, Some(project));
        let tab = snapshot.selected_tab().unwrap().id;
        let session = snapshot.selected_session().unwrap();
        assert_eq!(session.id, id);
        assert_eq!(session.artifact_owner, Some(owner));
        assert!(!session.is_terminal());
        assert_eq!(session.working_directory, "/tmp/first");
        assert_eq!(
            snapshot.selected_workspace().unwrap().tab_order(true),
            [Terminal(first), Terminal(tab), Review, Terminal(second),]
        );
        assert!(snapshot.open_artifact_tab(id, "Nested", true).is_none());
        assert!(snapshot.select_terminal_global(other));
        assert_eq!(*snapshot.for_storage(), saved);
        assert_eq!(snapshot.selected_session().unwrap().id, other);
        assert!(snapshot.remove_artifacts(|candidate| candidate == id));
        assert_eq!(snapshot, saved);
    }

    #[test]
    fn artifact_removal_preserves_nested_ratios_zoom_and_neighboring_panes() {
        let mut snapshot = WorkspaceSnapshot::default();
        snapshot.create_workspace(Path::new("/tmp/layout"));
        let owner = snapshot.selected_session().unwrap().id;
        let second = snapshot
            .split_selected_terminal(PaneSplitDirection::Down)
            .unwrap();
        let third = snapshot
            .split_selected_terminal(PaneSplitDirection::Right)
            .unwrap();
        snapshot.set_selected_split_ratio(&[], 3700);
        snapshot.set_selected_split_ratio(&[PaneBranch::Second], 6100);
        let original = snapshot.selected_tab().unwrap().layout.clone();
        for (owner, neighbor, direction) in [
            (owner, second, PaneSplitDirection::Left),
            (second, third, PaneSplitDirection::Down),
        ] {
            snapshot.open_artifact_tab(owner, "Test", true).unwrap();
            let tab = snapshot.selected_tab().unwrap().id;
            assert!(snapshot.merge_tab_into_pane(tab, neighbor, direction));
        }
        assert!(snapshot.select_terminal(third));
        assert!(snapshot.toggle_selected_pane_zoom());
        let stored = snapshot.for_storage();
        let restored = stored.selected_tab().unwrap();
        assert_eq!(restored.layout, original);
        assert_eq!(restored.selected_session_id, Some(third));
        assert_eq!(restored.zoomed_session_id, Some(third));
        assert!(restored.sessions.iter().all(SessionSnapshot::is_terminal));
        assert_eq!(snapshot.selected_tab().unwrap().sessions.len(), 5);
        assert!(matches!(stored.for_storage(), Cow::Borrowed(_)));
    }
}
