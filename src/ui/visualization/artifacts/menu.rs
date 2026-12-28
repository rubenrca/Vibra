//! AppKit tracks the overflow menu above the WebKit surface. Every command
//! comes from the host. HTML and script messages never enter this path.
use super::*;
use visualize::MenuEntry;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Command {
    Board,
    Preview,
    Code,
    History,
    Copy,
    Save,
    AddImage,
    Duplicate,
    Reload,
    Phone,
    Agent,
    Beside,
    Below,
    Tab,
    Window,
    Separator,
}

impl ArtifactCanvas {
    /// Only the focus-owning artifact pane or window receives these keys.
    /// Workspace overlays and in-progress tab drags keep their own Escape.
    pub(in crate::ui) fn host(canvas: &gpui::WeakEntity<Self>) -> Div {
        let toggle = canvas.clone();
        let canvas = canvas.clone();
        div()
            .on_action(move |_: &crate::ToggleArtifact, _, cx| {
                cx.stop_propagation();
                let _ = toggle.update(cx, |canvas, cx| canvas.reveal_owner(cx));
            })
            .on_key_down(move |event, window, cx| {
                let mods = event.keystroke.modifiers;
                let command = match event.keystroke.key.as_str() {
                    "escape" | "esc" if !mods.modified() => Command::History,
                    "s" if mods == gpui::Modifiers::command() => Command::Save,
                    "r" if mods == gpui::Modifiers::command() => Command::Reload,
                    _ => return,
                };
                if event.is_held
                    || cx.has_active_drag()
                    || window
                        .root::<WorkspaceView>()
                        .flatten()
                        .is_some_and(|view| view.read(cx).visual_covered(window, cx))
                {
                    return;
                }
                let _ = canvas.update(cx, |canvas, cx| {
                    if command == Command::History && !canvas.history_open {
                        return;
                    }
                    cx.stop_propagation();
                    canvas.run_command(command, Layout::new(window, canvas.pane_width), cx);
                });
            })
    }

    fn entry(&self, command: Command, layout: Layout) -> MenuEntry {
        use Command::*;
        let (title, symbol, key) = match command {
            Board => ("Show design board", "square.grid.2x2", ""),
            Preview => ("Show preview", "eye", ""),
            Code => ("Show code", "chevron.left.forwardslash.chevron.right", ""),
            History if self.history_open => ("Close history", "clock.arrow.circlepath", ""),
            History => ("Version history", "clock.arrow.circlepath", ""),
            Copy => ("Copy HTML", "doc.on.doc", ""),
            Save => ("Save offline HTML…", "arrow.down.to.line", "s"),
            AddImage => ("Add reference image…", "photo.badge.plus", ""),
            Duplicate => ("Duplicate frame", "square.on.square", ""),
            Reload
                if self
                    .history
                    .selected()
                    .is_some_and(|r| r.target.visual.source.embedded()) =>
            {
                ("Reload preview", "arrow.clockwise", "r")
            }
            Reload => ("Reload from file", "arrow.clockwise", "r"),
            Phone if self.phone => ("Fit to canvas", "desktopcomputer", ""),
            Phone => ("Preview at phone width", "iphone", ""),
            Agent => ("Go to agent", "terminal", "A"),
            Beside => (
                "Split beside agent",
                "rectangle.split.2x1",
                if layout.detached { "d" } else { "" },
            ),
            Below => (
                "Split below agent",
                "rectangle.split.1x2",
                if layout.detached { "D" } else { "" },
            ),
            Tab => ("Move to tab", "macwindow", ""),
            Window => ("Move to separate window", "arrow.up.right.square", ""),
            Separator => ("", "", ""),
        };
        MenuEntry { title, symbol, key }
    }

    fn commands(&self, layout: Layout) -> Vec<Command> {
        use Command::*;
        let mut items = Vec::new();
        if self.history.selected().is_some() {
            items.extend([Copy, Save, Duplicate, AddImage, Separator]);
            if !layout.modes() {
                for (mode, command) in [
                    (Mode::Board, Board),
                    (Mode::Preview, Preview),
                    (Mode::Code, Code),
                ] {
                    if self.mode != mode {
                        items.push(command);
                    }
                }
            }
            items.push(History);
            if self.mode == Mode::Preview {
                items.push(Phone);
            }
            if !self.history.is_pinned() {
                items.push(Reload);
            }
            items.push(Separator);
        }
        items.push(Agent);
        if self.grouped && !layout.detached {
            items.push(Tab);
        } else {
            items.extend([Beside, Below]);
        }
        if !layout.detached {
            items.extend([Separator, Window]);
        }
        items
    }

    pub(super) fn show_menu(
        &self,
        layout: Layout,
        anchor: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let commands = self.commands(layout);
        let entries = commands
            .iter()
            .map(|&item| self.entry(item, layout))
            .collect::<Vec<_>>();
        let Some(choice) = visualize::artifact_menu(window, anchor, &entries) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(index) = choice.recv().await
                && let Some(&command) = commands.get(index)
            {
                let _ = this.update(cx, |canvas, cx| canvas.run_command(command, layout, cx));
            }
        })
        .detach();
    }

    pub(super) fn run_command(&mut self, command: Command, layout: Layout, cx: &mut Context<Self>) {
        use Command::*;
        match command {
            Board | Preview | Code => {
                let mode = match command {
                    Board => Mode::Board,
                    Preview => Mode::Preview,
                    _ => Mode::Code,
                };
                if !layout.side_by_side() {
                    self.history_open = false;
                }
                if self.mode != mode {
                    self.change_mode(mode, cx);
                }
                cx.notify();
            }
            History => {
                self.history_open = !self.history_open;
                cx.notify();
            }
            Phone => {
                if !layout.side_by_side() {
                    self.history_open = false;
                }
                self.phone = !self.phone;
                cx.notify();
            }
            Copy => {
                if let Some(r) = self.history.selected() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        r.document.fragment.to_string(),
                    ));
                    self.announce(Notice::Copied, cx);
                }
            }
            Save => self.export(cx),
            AddImage => self.add_image(cx),
            Duplicate => self.duplicate(cx),
            Reload if !self.history.is_pinned() => {
                let target = self.history.selected().map_or(&self.target, |r| &r.target);
                if target.visual.source.embedded() {
                    self.board.reload();
                    self.presentation.reload_preview(cx);
                } else {
                    self.queue_read(
                        target.clone(),
                        ReadOptions {
                            reload: true,
                            ..Default::default()
                        },
                        cx,
                    );
                }
            }
            Agent => self.reveal_owner(cx),
            Beside => self.split_with_agent(PaneSplitDirection::Right, cx),
            Below => self.split_with_agent(PaneSplitDirection::Down, cx),
            Tab => self
                .presentation
                .move_to(cx.weak_entity(), Destination::Tab, cx),
            Window => self.detach(false, cx),
            Reload | Separator => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command::*, *};
    use crate::ui::visualization::artifacts::tests::target;

    #[gpui::test]
    fn narrow_panes_keep_hidden_tools_and_copy_the_version_being_reviewed(
        cx: &mut gpui::TestAppContext,
    ) {
        let tiny = Layout {
            width: 86.,
            detached: false,
        };
        let wide = Layout {
            width: 860.,
            detached: true,
        };
        let canvas = cx.new(|cx| {
            ArtifactCanvas::new(
                target("One"),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            let items = canvas.commands(tiny);
            for item in [Code, Phone, History, Copy, Save, Reload, Agent] {
                assert!(items.contains(&item));
            }
            assert!(items.contains(&Beside) && items.contains(&Below) && items.contains(&Window));
            assert!(canvas.entry(Beside, tiny).key.is_empty());
            canvas.grouped = true;
            let grouped = canvas.commands(tiny);
            assert!(grouped.contains(&Tab) && !grouped.contains(&Beside));
            canvas.grouped = false;
            let window_items = canvas.commands(wide);
            assert!(window_items.contains(&Beside) && window_items.contains(&Below));
            assert!(!window_items.contains(&Code));
            canvas.run_command(Phone, tiny, cx);
            assert!(canvas.phone);
            canvas.run_command(History, tiny, cx);
            canvas.run_command(Code, tiny, cx);
            assert!(!canvas.history_open);
            assert!(canvas.commands(tiny).contains(&Preview));
            assert!(!canvas.commands(tiny).contains(&Phone));
            canvas.publish(target("Two"), Delivery::Agent, cx);
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            canvas.run_command(History, wide, cx);
            canvas.select_version(1, cx);
            canvas.run_command(Preview, wide, cx);
            assert!(canvas.history_open);
            assert!(!canvas.commands(wide).contains(&Reload));
            canvas.run_command(Reload, wide, cx);
            assert!(canvas.reading.is_none());
            canvas.run_command(Copy, wide, cx);
            assert!(canvas.notice.unwrap().in_title(wide));
            assert!(!canvas.notice.unwrap().in_title(tiny));
            assert!(!Notice::Message("Could not save the HTML file.").in_title(wide));
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "One");
            canvas.run_command(Save, wide, cx);
        });
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
    }
}
