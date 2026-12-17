use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use async_channel::Receiver;
use uuid::Uuid;

use super::terminal_keyboard::TerminalKeyInput;
use crate::domain::agents::{AgentAttention, AgentRuntimeState};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalSize {
    pub columns: u16,
    pub rows: u16,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            columns: 80,
            rows: 24,
            cell_width: 8.0,
            cell_height: 18.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalRgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl TerminalRgb {
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }
}

/// Default PTY colors derived from a theme so the grid matches chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalPalette {
    pub background: TerminalRgb,
    pub foreground: TerminalRgb,
    pub cursor: TerminalRgb,
    pub ansi: [TerminalRgb; 16],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCell {
    pub row: usize,
    pub column: usize,
    /// `None` is a single ASCII space and allocates nothing.
    glyph: Option<Box<str>>,
    pub foreground: TerminalRgb,
    pub background: TerminalRgb,
    pub underline_color: TerminalRgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: TerminalUnderline,
    pub strikeout: bool,
    pub hidden: bool,
    pub wide_spacer: bool,
    pub selected: bool,
    pub hyperlink: Option<Box<str>>,
}

impl TerminalCell {
    pub fn encode_glyph(text: &str) -> Option<Box<str>> {
        if text == " " {
            None
        } else {
            Some(Box::from(text))
        }
    }

    pub fn blank(row: usize, column: usize) -> Self {
        Self {
            row,
            column,
            glyph: None,
            foreground: TerminalRgb::new(0, 0, 0),
            background: TerminalRgb::new(0, 0, 0),
            underline_color: TerminalRgb::new(0, 0, 0),
            bold: false,
            italic: false,
            underline: TerminalUnderline::None,
            strikeout: false,
            hidden: false,
            wide_spacer: false,
            selected: false,
            hyperlink: None,
        }
    }

    pub fn with_text(
        row: usize,
        column: usize,
        text: &str,
        foreground: TerminalRgb,
        background: TerminalRgb,
    ) -> Self {
        Self {
            row,
            column,
            glyph: Self::encode_glyph(text),
            foreground,
            background,
            underline_color: foreground,
            bold: false,
            italic: false,
            underline: TerminalUnderline::None,
            strikeout: false,
            hidden: false,
            wide_spacer: false,
            selected: false,
            hyperlink: None,
        }
    }

    pub fn set_hyperlink(&mut self, uri: Option<&str>) {
        self.hyperlink = uri.map(Box::from);
    }

    pub fn text(&self) -> &str {
        self.glyph.as_deref().unwrap_or(" ")
    }

    #[cfg(test)]
    pub fn glyph_is_heap_allocated(&self) -> bool {
        self.glyph.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_cells_do_not_allocate_a_heap_string() {
        let blank = TerminalCell::blank(0, 0);
        assert_eq!(blank.text(), " ");
        assert!(!blank.glyph_is_heap_allocated());
        let glyph = TerminalCell::with_text(
            0,
            1,
            "A",
            TerminalRgb::new(1, 2, 3),
            TerminalRgb::new(0, 0, 0),
        );
        assert_eq!(glyph.text(), "A");
        assert!(glyph.glyph_is_heap_allocated());
    }

    #[test]
    fn hyperlink_opening_is_limited_to_expected_schemes() {
        assert!(is_safe_hyperlink("https://example.com"));
        assert!(is_safe_hyperlink("http://example.com"));
        assert!(is_safe_hyperlink("mailto:hello@example.com"));
        assert!(is_safe_hyperlink("file:///tmp/notes.md"));
        assert!(!is_safe_hyperlink("javascript:alert(1)"));
        assert!(!is_safe_hyperlink("data:text/html,hi"));
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TerminalUnderline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalCursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCursor {
    pub row: usize,
    pub column: usize,
    pub shape: TerminalCursorShape,
    pub blinking: bool,
}

/// BGRA pixels shared by all placements of the same image. Each new set of
/// pixels has a distinct generation, even if the program reused an image id.
#[derive(Debug, PartialEq, Eq)]
pub struct TerminalBitmap {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalImage {
    pub bitmap: Arc<TerminalBitmap>,
    pub layer: u32,
    pub z: i32,
    pub column: i32,
    pub row: i32,
    pub offset: [u32; 2],
    pub size: [u32; 2],
    pub cell: [u32; 2],
    /// Cropped region in source pixels (x, y, width, height).
    pub source: [u32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalSnapshot {
    pub columns: usize,
    pub rows: usize,
    pub lines: Vec<Arc<[TerminalCell]>>,
    pub cursor: Option<TerminalCursor>,
    pub display_offset: usize,
    pub history_size: usize,
    pub images: Vec<TerminalImage>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalInputMode {
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub alternate_screen: bool,
    pub alternate_scroll: bool,
    pub focus_reporting: bool,
    pub mouse_report_click: bool,
    pub mouse_drag: bool,
    pub mouse_motion: bool,
    pub sgr_mouse: bool,
    pub utf8_mouse: bool,
    pub disambiguate_escape_codes: bool,
    pub report_event_types: bool,
    pub report_alternate_keys: bool,
    pub report_all_keys_as_escape_codes: bool,
    pub report_associated_text: bool,
}

impl TerminalInputMode {
    pub fn mouse_mode(self) -> bool {
        self.mouse_report_click || self.mouse_drag || self.mouse_motion
    }

    pub fn kitty_keyboard(self) -> bool {
        self.disambiguate_escape_codes
            || self.report_event_types
            || self.report_alternate_keys
            || self.report_all_keys_as_escape_codes
            || self.report_associated_text
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalPoint {
    pub row: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TerminalCellSide {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TerminalSelectionType {
    #[default]
    Simple,
    Block,
    Semantic,
    Lines,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TerminalSearchDirection {
    Previous,
    #[default]
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalAgentKindSource {
    Process,
    /// The agent named itself in its own status report (OSC 7501 `app`).
    Program,
    Title,
    Screen,
}

/// Where an agent's activity came from: its own status report, or text and
/// titles read off the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalAgentStateSource {
    Program,
    Heuristic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalAgentPresence {
    pub kind: String,
    pub kind_source: TerminalAgentKindSource,
    pub state: AgentRuntimeState,
    pub state_source: TerminalAgentStateSource,
    /// Why a waiting agent waits, when the agent said so itself.
    pub attention: Option<AgentAttention>,
    /// Foreground process group owning the TTY. This pins aliases and waits to
    /// the live agent process instead of to the pane that happens to contain it.
    pub process_id: Option<u32>,
}

/// A program's activity in the Program Status Protocol's vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

/// What a blocked program needs from the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramBlock {
    Permission,
    Question,
    Auth,
}

/// The foreground program's own account of its activity: OSC 7501 (Program
/// Status Protocol), or OSC 9;4 progress from a program that never spoke it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalProgramStatus {
    /// Process group that owned the TTY when the program last reported. A
    /// report from a group that has since left the foreground is stale.
    pub process_group: Option<u32>,
    /// First report of this program run, to tell boot work from a turn.
    pub started_at: Instant,
    /// Stable program identifier such as `claude-code` or `codex`.
    pub app: Option<String>,
    /// The program and its child records folded into one state: a block
    /// anywhere wins, then work anywhere, then the program's own state.
    pub state: ProgramState,
    pub block: Option<ProgramBlock>,
}

#[derive(Clone)]
pub enum TerminalEvent {
    Wakeup,
    Title(String),
    ResetTitle,
    ClipboardStore(String),
    ClipboardLoad(Arc<dyn Fn(&str) -> String + Send + Sync>),
    Bell,
    /// OSC 9 / OSC 777: the program asked the terminal to notify the user.
    DesktopNotification {
        title: String,
        body: String,
    },
    /// The backend cannot safely continue; its last valid snapshot may remain
    /// visible while the PTY shuts down. Preserve this error after `Exit`.
    Failed(String),
    Exit(Option<i32>),
}

/// Boundary between the workspace/UI and the terminal emulator.
pub trait TerminalPort: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn spawn(
        &self,
        session_id: Uuid,
        working_directory: &Path,
        environment: &HashMap<String, String>,
    ) -> Result<Arc<dyn TerminalHandle>>;
}

pub trait TerminalHandle: Send + Sync {
    fn events(&self) -> Receiver<TerminalEvent>;
    fn send_input(&self, input: Vec<u8>) -> Result<()>;
    /// Backends that queue writes must encode the key after parsing pending
    /// output, since it may restore the shell's keyboard mode.
    fn send_key_input(&self, input: TerminalKeyInput) -> Result<()>;
    fn resize(&self, size: TerminalSize) -> Result<()>;
    fn scroll(&self, lines: i32);
    fn clear_scrollback(&self);
    fn snapshot(&self) -> Arc<TerminalSnapshot>;
    fn input_mode(&self) -> TerminalInputMode;
    fn current_working_directory(&self) -> Option<PathBuf> {
        None
    }
    /// Basename (or full path) of the process currently owning the TTY, when known.
    /// Used to detect coding agents even before their UI prints a brand string.
    fn foreground_process_name(&self) -> Option<String> {
        None
    }
    /// Process group currently owning the TTY, when the platform exposes it.
    fn foreground_process_id(&self) -> Option<u32> {
        None
    }
    /// The shell the terminal started, while it runs: the root of every
    /// process started from the terminal.
    fn shell_process_id(&self) -> Option<u32> {
        None
    }
    /// Text from the bottom of the terminal buffer, independent of the user's
    /// current scroll position. Implementations may fall back to `None`.
    fn recent_text(&self, _lines: usize) -> Option<String> {
        None
    }
    /// The status the foreground program reports about itself, if any.
    fn program_status(&self) -> Option<TerminalProgramStatus> {
        None
    }
    /// Changes whenever `program_status` may have changed.
    fn program_status_generation(&self) -> u64 {
        0
    }
    fn clear_selection(&self);
    fn start_selection(
        &self,
        selection_type: TerminalSelectionType,
        point: TerminalPoint,
        side: TerminalCellSide,
    );
    fn update_selection(&self, point: TerminalPoint, side: TerminalCellSide);
    fn selection_text(&self) -> Option<String>;
    fn search(&self, query: &str, direction: TerminalSearchDirection) -> Result<bool>;
    /// One bounded search slice. `None` means the caller should schedule
    /// another slice; the default keeps simple backends compatible.
    fn search_step(
        &self,
        query: &str,
        direction: TerminalSearchDirection,
        _continuation: bool,
    ) -> Result<Option<bool>> {
        self.search(query, direction).map(Some)
    }
    fn hyperlink_at(&self, point: TerminalPoint) -> Option<String>;
    fn acknowledge_wakeup(&self);
    fn shutdown(&self);
}

pub fn is_safe_hyperlink(uri: &str) -> bool {
    ["https://", "http://", "mailto:", "file://"]
        .iter()
        .any(|scheme| uri.starts_with(scheme))
}
