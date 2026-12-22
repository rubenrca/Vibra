//! The WebKit top document is owned by Vibra. Plugin assets, model content
//! and UI state all stay in an opaque-origin child with no native commands.
use crate::domain::chat::visualize::MAX_BYTES;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::sync::Arc;

pub(super) const SLOT: &str = "<!--__INLINE_VISUALIZATION_FRAGMENT__-->";
const LIBRARIES: &[&str] = &[
    "https://persistent.oaistatic.com/plugins/visualize/",
    "https://cdn.jsdelivr.net",
    "https://cdnjs.cloudflare.com",
    "https://unpkg.com",
    "https://esm.sh",
    "https://fonts.bunny.net",
    "https://fonts.googleapis.com",
    "https://fonts.gstatic.com",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub background: u32,
    pub foreground: u32,
    pub accent: u32,
}

pub struct Document {
    pub fragment: Arc<str>,
    kit: Option<(String, String)>,
    pub uses_libraries: bool,
}

fn policy(frame: bool, libraries: bool) -> String {
    let assets = if libraries {
        LIBRARIES.join(" ")
    } else {
        String::new()
    };
    let frames = if frame { "'none'" } else { "'self' about:" };
    format!(
        "default-src 'none'; base-uri 'none'; form-action 'none'; object-src 'none'; \
        frame-src {frames}; connect-src 'none'; worker-src 'none'; \
        script-src 'unsafe-inline' {assets}; style-src 'unsafe-inline' {assets}; \
        font-src data: {assets}; img-src data: blob:; media-src data: blob:"
    )
}

impl Document {
    pub(super) fn new(fragment: Arc<str>, kit: Option<(String, String)>) -> Option<Self> {
        if fragment.len() > MAX_BYTES || fragment.contains('\0') || fragment.trim().is_empty() {
            return None;
        }
        let uses_libraries =
            LIBRARIES.iter().any(|s| fragment.contains(s)) || fragment.contains("data-lucide");
        Some(Self {
            fragment,
            kit,
            uses_libraries,
        })
    }

    pub fn html(&self, theme: Theme, allow_libraries: bool, state: &str) -> String {
        self.build(theme, allow_libraries, state, include_str!("shell.js"), "")
    }

    pub fn canvas_html(&self, theme: Theme, allow_libraries: bool, state: &str) -> String {
        self.build(
            theme,
            allow_libraries,
            state,
            include_str!("shell.js"),
            include_str!("reference.js"),
        )
    }

    /// Called only with the destination returned by the native save panel.
    pub fn save_html(&self, path: &std::path::Path, theme: Theme) -> anyhow::Result<()> {
        anyhow::ensure!(
            path.is_absolute()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("html")),
            "Invalid HTML destination"
        );
        crate::infrastructure::paths::atomic_write(path, self.export_html(theme).as_bytes())
    }

    /// An export is a fresh offline copy. Never serialize widget state,
    /// borrowed library permissions or a native message handler.
    pub fn export_html(&self, theme: Theme) -> String {
        self.build(
            theme,
            false,
            "",
            r#"(data) => {
            document.getElementById("visual").srcdoc = new TextDecoder().decode(
                Uint8Array.from(atob(data), c => c.charCodeAt(0)));
        }"#,
            "",
        )
    }

    fn build(
        &self,
        theme: Theme,
        allow_libraries: bool,
        state: &str,
        shell: &str,
        reference: &str,
    ) -> String {
        let online = self.uses_libraries && allow_libraries;
        let (styles, runtime) = self
            .kit
            .as_ref()
            .map(|(style, html)| (style.as_str(), html.as_str()))
            .unwrap_or(("", SLOT));
        let content = runtime.replacen(SLOT, &self.fragment, 1);
        let css = if self.kit.is_none() {
            include_str!("base.css")
        } else {
            ""
        };
        let bridge = include_str!("frame.js");
        let inner = policy(true, online);
        let outer = policy(false, online);
        let scheme = if theme.dark { "dark" } else { "light" };
        let bg = theme.background & 0xffffff;
        let fg = theme.foreground & 0xffffff;
        let accent = theme.accent & 0xffffff;
        // Base64 keeps even a literal </script> or </iframe> inside the
        // untrusted payload from ending the outer document's script.
        let saved = STANDARD.encode(state);
        let frame = format!(
            r#"<!doctype html><html data-visualize-standalone><head>
<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="{inner}">
<meta name="referrer" content="no-referrer"><meta http-equiv="x-dns-prefetch-control" content="off">
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>{css}{styles}
:root{{color-scheme:{scheme};--color-background-primary:#{bg:06x};--background:#{bg:06x};--color-text-primary:#{fg:06x};--foreground:#{fg:06x};--primary:#{accent:06x}}}
html>body{{margin:0;padding:0;min-width:0;height:auto;overflow-wrap:anywhere}}
</style></head><body><script>({bridge})("{saved}");{reference}</script>{content}</body></html>"#
        );
        let payload = STANDARD.encode(frame);
        format!(
            r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="{outer}">
<meta name="referrer" content="no-referrer">
<style>html,body,iframe{{width:100%;height:100%;margin:0;border:0;display:block;overflow:hidden;background:#{bg:06x}}}</style></head>
<body><iframe id="visual" title="Interactive visualization" sandbox="allow-scripts" referrerpolicy="no-referrer" allow="camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'; display-capture 'none'; payment 'none'; fullscreen 'none'"></iframe>
<script>({shell})("{payload}")</script></body></html>"#
        )
    }
}
