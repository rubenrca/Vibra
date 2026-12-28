---
name: vibra-visualize
description: In a Vibra terminal, proactively show interactive prototypes, design variants, charts, diagrams, simulations and what-if comparisons in the local canvas when trying or inspecting something would help. Use for visual iteration even without an explicit keyword. Skip ordinary code changes, short answers and text-only requests.
---

# Vibra Visualize

Use in a Vibra terminal with `TERM_PROGRAM=Vibra` and `VIBRA_CLI` available or when Vibra's MCP tools are offered. In native Vibra chats follow the chat delivery instructions. Elsewhere use the host's normal capabilities. Never print credentials or environment dumps.

Choose the smallest useful interaction. For a design, make the primary action work and let the user compare real alternatives. For an explanation, link a control to the result it changes. For measured data, keep units and provenance clear. Identify illustrative values. A preview does not replace requested implementation work.

## Publish

Prefer `vibra_chart` for structured data or `vibra_visualize` for a custom artifact if those tools are available. Otherwise use the shell with a quoted heredoc, preserving literal content. Submit once per complete revision from the same pane. Vibra displays the result and keeps version history. Acknowledge successful delivery briefly. If a tool is blocked, respect the current permissions and report that the preview did not open.

```sh
"$VIBRA_CLI" visualize --format chart <<'VIBRA_END'
{"type":"line","title":"Sample build time","unit":"s","labels":["Mon","Tue","Wed"],"series":[{"name":"Build","values":[42,31,29]}]}
VIBRA_END
```

Use `bar` for categories (up to 80) or `line` for ordered samples (up to 512), one to six named series of equal length, finite numbers, optional unit. Vibra supplies selection, series toggles and a data table. Keep chart JSON below 128 KiB.

## Custom interactions

For design work publish one complete fragment per screen. Give each screen a distinct short title to place it on the same board. Repeat the exact title when revising a screen. Use a root such as `<main data-vibra-width="390" data-vibra-height="844">` for a phone or `<main data-vibra-width="1280">` for a full page with automatic height. The user can arrange frames, zoom out to compare and open a frame in Preview.

To add an existing user-supplied or generated PNG, JPEG or WebP as a reference, use `"$VIBRA_CLI" visualize --format image --title "Reference" < example.png`. The user can mark a point and share its coordinates as percentages from the top left. This does not grant permission to take screenshots or access unrelated files.

Use one self-contained HTML fragment under 1 MB, with scoped CSS, inline JavaScript and embedded data. No project files, server, network or external dependencies are needed. The isolated preview has no access to the shell, files, or parent window. Use responsive layout, keyboard-accessible controls and a legible initial view. Available CSS variables include `--background`, `--foreground`, `--primary`, `--border` and `--viz-series-1` through `--viz-series-6`.

```sh
"$VIBRA_CLI" visualize --title "Travel time" <<'VIBRA_END'
<section id="trip">
  <label>Speed <input type="range" min="20" max="80" step="5"></label>
  <output aria-live="polite"></output>
</section>
<script>
(() => {
  const root = document.getElementById("trip");
  const slider = root.querySelector("input");
  const saved = window.openai.widgetState?.modelContent?.speed;
  slider.value = Number.isFinite(saved) ? saved : 40;
  function render() {
    const speed = slider.valueAsNumber;
    const minutes = Math.round(60 * 20 / speed);
    root.querySelector("output").textContent = speed+" km/h · 20 km in "+minutes+" min";
    return {speed, minutes};
  }
  render();
  slider.oninput = () => window.openai.setWidgetState({modelContent:render()});
})();
</script>
VIBRA_END
```

Restore `window.openai.widgetState` before rendering. On meaningful changes save a full snapshot with `window.openai.setWidgetState({modelContent, privateContent})`, up to 16 KiB combined. Put concise shareable selections in modelContent and local-only UI state in privateContent. Keep secrets out of both. A user click can call `window.openai.sendFollowUpMessage({prompt, title})` to suggest a follow-up for review. Vibra never submits it automatically.

For adjustable mockups, bind a plain state object to design controls. Call your render function before binding. In the following example, render reads state and applies it to the preview.

```js
const tweaks = new Tweak({container: preview, onChange: render});
tweaks.addSlider(state, "radius", {label:"Corner radius", min:0, max:30, unit:"px"});
tweaks.addColorPicker(state, "accent", {label:"Accent"});
tweaks.addToggle(state, "compact", {label:"Compact"});
tweaks.addSelect(state, "layout", {label:"Layout", options:["Grid","List"]});
```

For distinct variants use a `.viz-carousel` with one direct child per version and a descriptive `data-variant` name on each child. Only the first child starts visible. Keep selections intact when toggling variants. When asked for a revision, start from the selected version and shared choices, then publish a complete updated snapshot.
