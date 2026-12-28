//! Small shared instructions for native turns, terminal hooks and tool discovery.
//! The model decides whether interaction helps, even on a prompt with no keywords.
pub const WHEN: &str = "Proactively use Vibra Visualize when trying a design, comparing options or data, tracing a flow, or changing inputs to see what happens would clarify the answer. No special keyword is required. Prefer concise text for simple facts, ordinary coding tasks or text-only requests. A preview does not replace requested implementation or file changes.";

pub const INTERACTION: &str = "Build responsive, accessible, self-contained HTML fragments with embedded CSS and JS, real local interactions and a useful first view. No server, network, external dependencies, forms that submit, or project files for previews. Read window.openai.widgetState on load. After meaningful changes call window.openai.setWidgetState({modelContent: { /* concise shareable selection */ }, privateContent: { /* local UI */ }}) (16 KiB total, no secrets). A user click may request review via window.openai.sendFollowUpMessage({prompt, title}). Nothing is sent automatically. For design variants use new Tweak({container: element, onChange: render}) with addSlider(state, 'radius', {min:0,max:32,label:'Radius'}), addColorPicker, addSelect or addToggle. Return complete revisions.";

pub const BOARD: &str = "For design exploration, give each screen a short distinct title to place it on the same design board. Keep its exact title when revising. Set data-vibra-width on the root element for an intended viewport (e.g. 390 or 1280). Height follows content unless data-vibra-height is set. Each frame must work independently.";

// Refresh the session hint on likely follow-ups. Never echo user text into
// the hook output or turn a keyword into a compulsory tool call.
pub fn relevant(text: &str) -> bool {
    let lower = text.to_lowercase();
    if [
        "text only",
        "plain text only",
        "solo texto",
        "sin gráficos",
        "no visuals",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        return false;
    }
    [
        "visualiz",
        "visualis",
        "gráfic",
        "grafic",
        "chart",
        "diagram",
        "preview",
        "vibra artifact",
        "an artifact",
        "un artifact",
        "un artefacto",
        "@artifact",
        "prototip",
        "prototyp",
        "mockup",
        "wireframe",
        "lienzo",
        "dashboard",
        "cómo quedaría",
        "como quedaria",
        "cómo se vería",
        "como se veria",
        "muéstrame cómo",
        "muestrame como",
        "probemos",
        "simula",
        "what if",
        "what happens if",
        "cómo cambia",
        "que pasa si",
        "qué pasa si",
        "comparar",
        "compare ",
        "diseñ",
        "disena",
        "compara ",
        "variantes",
        "layout options",
        "design options",
        "design a ",
        "design the ",
        "look like",
        "interactive demo",
    ]
    .iter()
    .any(|s| lower.contains(s))
}

pub fn terminal_hint() -> String {
    format!(
        r#"{WHEN} Publish a complete interactive artifact in this pane with the vibra_visualize tool if offered, or pipe a literal quoted heredoc to "$VIBRA_CLI" visualize --title "Short name". Use --format chart for a JSON line or bar chart. Run "$VIBRA_CLI" visualize guide for formats and examples. Re-publish for live revisions. Respect the current tool permissions. {BOARD} {INTERACTION}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relevant_without_magic_words() {
        for prompt in [
            "¿Cómo se vería el menú?",
            "What if speed doubles?",
            "Probemos tres variantes",
            "Compare the two trends",
        ] {
            assert!(relevant(prompt));
        }
        for prompt in [
            "solo texto, compara los gráficos",
            "fix this Rust error",
            "explain the test artifact",
        ] {
            assert!(!relevant(prompt));
        }
    }
}
