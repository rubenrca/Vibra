//! Links from Changes to the same project's full history and GitHub review.
use super::{
    Context, RepositoryTab, Window, WorkFilter, WorkItem, WorkKind, WorkspaceSection, WorkspaceView,
};
use crate::ui::theme::{CONTROL_RADIUS, colors, frame_hover};
use crate::ui::workspace_view::sidebar_tooltip;
use gpui::{IntoElement, div, prelude::*, px, svg};

impl WorkspaceView {
    fn inspector_pull(&self) -> Option<&WorkItem> {
        let project = self.snapshot.selected_project_id?;
        let branch = &self.current_branch_summary()?.branch;
        let refs = self
            .project_folder(project)
            .and_then(|root| self.repo_refs(&root));
        let filter = WorkFilter {
            project: Some(project),
            kind: Some(WorkKind::PullRequest),
            ..Default::default()
        };
        self.work_inbox
            .github
            .items
            .iter()
            .filter(|item| !item.completed && item.project_id == Some(project))
            .filter(|item| {
                item.pull.as_ref().is_some_and(|pull| {
                    // A fork may use a common name such as main. In that case
                    // only trust a local match verified by the head commit.
                    (!pull.cross_repository
                        && !pull.head_ref.is_empty()
                        && pull.head_ref == *branch)
                        || refs
                            .and_then(|refs| super::local::match_pull_branch(refs, pull))
                            .is_some_and(|local| local.name == *branch)
                })
            })
            .filter(|item| filter.matches(item, &self.settings.inbox))
            .max_by_key(|item| item.updated_at)
    }

    fn open_inspector_repository(
        &mut self,
        tab: RepositoryTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = if tab == RepositoryTab::PullRequests {
            self.inspector_pull()
                .map(|item| (item.url.clone(), item.relation))
        } else {
            None
        };
        self.scope_inbox_to_active_project();
        self.work_inbox.show_item_actions = false;
        if tab == RepositoryTab::PullRequests {
            self.work_inbox.filter.query.clear();
            self.work_inbox.filter.unread_only = false;
            if let Some((url, relation)) = &target {
                self.work_inbox.collapsed_groups.remove(relation);
                self.work_inbox
                    .tab_selection
                    .insert(WorkKind::PullRequest, url.clone());
            }
        }
        self.select_section(WorkspaceSection::Inbox, window, cx);
        self.select_repository_tab(tab, cx);
        if target.is_some() {
            self.work_inbox.detail_open = true;
        }
        if let Some((url, _)) = target
            && self.work_inbox.selected.as_ref() != Some(&url)
        {
            self.select_work_item(&url, cx);
        }
    }

    pub(in crate::ui::workspace_view) fn inspector_repository_links(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pull = self.inspector_pull();
        let links = [
            (
                "inspector-history",
                RepositoryTab::History,
                "chrome-icons/git-commit.svg",
                "History".to_owned(),
                "View all commits and branches".to_owned(),
            ),
            (
                "inspector-pull",
                RepositoryTab::PullRequests,
                "chrome-icons/git-pull-request.svg",
                pull.map_or_else(
                    || "Pull requests".to_owned(),
                    |p| format!("PR {}", p.reference),
                ),
                pull.map_or_else(
                    || "View pull requests for this space".to_owned(),
                    |p| p.title.clone(),
                ),
            ),
        ];
        div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(40.0))
            .px(px(8.0))
            .gap(px(4.0))
            .border_t_1()
            .border_color(colors().border_subtle)
            .children(links.map(|(id, tab, icon, label, hint)| {
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .group("inspector-link")
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(27.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .rounded(px(CONTROL_RADIUS))
                    .text_color(colors().muted)
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(|b| b.bg(frame_hover()).text_color(colors().foreground))
                    .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_inspector_repository(tab, window, cx)
                    }))
                    .child(
                        svg()
                            .path(icon)
                            .size(px(14.0))
                            .flex_none()
                            .text_color(colors().muted)
                            .group_hover("inspector-link", |i| i.text_color(colors().foreground)),
                    )
                    .child(div().min_w(px(0.0)).truncate().child(label))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_items::pull_fixture;
    use crate::ports::git::GitBranchSummary;
    use crate::ui::workspace_view::tests::open_recording_workspace;
    use uuid::Uuid;

    #[gpui::test]
    fn changes_selects_the_active_project_and_branch_not_a_fork_or_another_space(
        cx: &mut gpui::TestAppContext,
    ) {
        let (root, _, _, window) = open_recording_workspace(cx, "inspector-links");
        window
            .update(cx, |view, window, cx| {
                let project = view.snapshot.selected_project_id.unwrap();
                view.branch_summary = Some((
                    view.project_root(),
                    GitBranchSummary {
                        branch: "feature/search".into(),
                        ahead: 0,
                        behind: 0,
                        dirty: true,
                    },
                ));
                let mut pull = pull_fixture();
                pull.project_id = Some(project);
                let mut other = pull.clone();
                other.url.push_str("-other");
                other.project_id = Some(Uuid::new_v4());
                other.updated_at += 1;
                let mut fork = pull.clone();
                fork.url.push_str("-fork");
                fork.pull.as_mut().unwrap().cross_repository = true;
                fork.updated_at += 2;
                view.work_inbox.github.items = vec![other, fork];
                assert!(view.inspector_pull().is_none());
                view.work_inbox.github.items.push(pull.clone());
                view.work_inbox.filter.query = "another issue".into();
                view.work_inbox.collapsed_groups.insert(pull.relation);
                assert_eq!(view.inspector_pull().unwrap().url, pull.url);
                view.open_inspector_repository(RepositoryTab::PullRequests, window, cx);
                assert_eq!(view.work_inbox.selected.as_ref(), Some(&pull.url));
                assert_eq!(view.work_inbox.filter.project, Some(project));
                assert!(!view.work_inbox.collapsed_groups.contains(&pull.relation));
                view.open_inspector_repository(RepositoryTab::History, window, cx);
                assert_eq!(view.settings.inbox.tab, RepositoryTab::History);
                assert_eq!(view.history_project(), Some(project));
                window.remove_window();
            })
            .unwrap();
        cx.run_until_parked();
        std::fs::remove_dir_all(root).unwrap();
    }
}
