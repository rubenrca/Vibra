use super::*;
use crate::ui::theme::{frame, mix};

impl ArtifactCanvas {
    pub(super) fn latest_banner(
        &self,
        layout: Layout,
        selected: u64,
        latest: u64,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(32.))
            .mb(px(layout.inset().min(8.)))
            .bg(mix(frame(), colors().accent, 0.08))
            .text_size(px(11.5))
            .when(layout.width >= 345., |d| {
                d.child(format!("Viewing version {selected}"))
            })
            .child(
                action(
                    "artifact-latest".into(),
                    if layout.width >= 190. {
                        format!("Go to latest · v{latest}")
                    } else {
                        "Latest".to_owned()
                    },
                )
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colors().accent)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(r) = this.history.current() {
                        this.select_version(r.number, cx);
                    }
                    this.history_open = false;
                })),
            )
    }

    pub(super) fn versions(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let selected = self.history.selected().map(|r| r.number);
        let now = unix_now();
        let mut list = div()
            .id("artifact-versions")
            .debug_selector(|| "artifact-versions".into())
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .px(px(6.))
            .pb(px(6.));
        let frame = self.history.selected().map(|r| r.frame);
        for (i, revision) in self
            .history
            .iter()
            .filter(|r| Some(r.frame) == frame)
            .enumerate()
        {
            let number = revision.number;
            let active = Some(number) == selected;
            list = list.child(
                div()
                    .id(("artifact-version", number))
                    .debug_selector(move || format!("artifact-version-{number}"))
                    .h(px(50.))
                    .mb(px(2.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(mix(colors().panel, colors().accent, 0.12)))
                    .when(!active, |d| d.hover(|d| d.bg(frame_hover())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(colors().foreground)
                                    .child(div().truncate().child(format!("Version {number}")))
                                    .when(i == 0 && layout.width >= 195., |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(colors().muted)
                                                .child("Latest"),
                                        )
                                    }),
                            )
                            .child(div().truncate().text_size(px(11.)).child(format!(
                                "{} · {} kB",
                                relative_time(now, revision.created),
                                revision.document.fragment.len().div_ceil(1000),
                            ))),
                    )
                    .when(active, |d| {
                        d.child(
                            svg()
                                .path("chrome-icons/check.svg")
                                .size(px(14.))
                                .text_color(colors().accent),
                        )
                    })
                    .tooltip({
                        let title = revision.target.visual.title.clone();
                        move |_, cx| sidebar_tooltip(title.clone(), cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.history_open = layout.side_by_side();
                        this.select_version(number, cx);
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .bg(colors().panel)
            .border_color(colors().border_subtle)
            .when(layout.side_by_side(), |d| d.w(px(210.)).flex_none())
            .when(!layout.side_by_side(), |d| d.flex_1())
            .rounded(px(layout.inset().min(10.) + 1.))
            .border_1()
            .child(
                div()
                    .h(px(42.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(15.))
                    .pr(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors().foreground)
                            .child(
                                self.history
                                    .selected()
                                    .map(|r| r.target.visual.title.clone())
                                    .unwrap_or_else(|| "Version history".into()),
                            ),
                    )
                    .child(
                        tool(
                            "artifact-close-history".into(),
                            "Close history",
                            "chrome-icons/close.svg",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.history_open = false;
                            cx.notify();
                        })),
                    ),
            )
            .child(list)
    }
}
