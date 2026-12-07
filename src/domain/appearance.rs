use serde::{Deserialize, Serialize};

/// How the app chooses light versus dark for themes that support both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    Light,
    Dark,
    #[default]
    #[serde(other)]
    System,
}

/// The materials the window and its cards are made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceStyle {
    /// A frame of frosted glass under nearly solid cards, with light along
    /// the edges of cards, tabs, and menus.
    Glass,
    /// The blurred desktop under dense surfaces.
    #[default]
    #[serde(other)]
    Classic,
}
