# Vibra

A native macOS development workspace written in Rust with GPUI. It brings
persistent terminals, native chats, spaces, Git diffs, pull request review, and AI
agent tracking into a single window.

![Vibra](docs/vibra-workspace.png)

## Install

Download the latest `Vibra.dmg` from [tryvibra.dev](https://tryvibra.dev) or
[Releases](https://github.com/rubenrca/Vibra/releases/latest).
Open the disk image and drag Vibra to Applications.
Vibra requires macOS 14 or later and updates itself with Sparkle (`⌘U` checks for
updates).

## Features

- **Spaces and tabs.** Spaces lists project folders. The tab bar stays above
  the current workspace as you resize or hide either sidebar. Drag a tab to
  another tab’s edge to reorder it or onto its center to split. Drag a pane’s
  header to move it or double-click to zoom. Closing the last tab leaves its
  folder available. Vibra restores tabs and panes when it reopens.
- **Terminal.** `⌘T` opens your login shell with its own startup files and
  prompt. Vibra uses a native PTY with `libghostty-vt` emulation, GPUI/Metal
  rendering, xterm and Kitty keyboard, SGR mouse, IME, search, and OSC 8 links.
- **Chat.** `⇧⌘T` opens a new conversation. Install and sign in to the Codex,
  Claude Code, or Gemini CLI you choose. Pick a folder, model, and access level
  before sending. Chats start with read-only access. Expand a reply’s activity
  and file list or open that reply’s diff. Settings → General → New sessions
  controls the + button and newly opened folders. Right-click + to choose
  Chat or Terminal without changing the default. The shortcuts stay fixed.
  Drag a file from Files or Finder into a chat to add a reference, or into
  a terminal to paste its quoted path. Neither action sends the input.
- **[Vibra Visualize and Artifacts](#vibra-artifacts).** Explore interactive
  prototypes, sample data and reference images alongside your agent. Compare
  frames on a design board, try a change and share a selection with another agent.
- **Files and Changes.** Browse project files or review changes in a unified or
  split diff. **Last turn** compares the most recent recorded agent turn in
  this repository during this run. **Local** shows all uncommitted changes.
  **Branch** compares two references or a base with the working tree.
  The panel leaves your index, branch and remotes alone. Open a commit on
  the graph or jump to the current branch’s pull request.
- **Repository.** Browse all branches or the current branch in **History**.
  Open a commit to see its files and patch. **Pull requests** and **Issues**
  use the GitHub CLI (`gh`). Read the conversation, files, commits and checks.
  The **…** menu reveals collaboration actions. In a narrow window, use
  the back arrow or `Esc` to return to the list.
- **Agents.** Detects Claude Code, Codex, Gemini, Grok, OpenCode, Cursor, Aider,
  Amp, Goose, and Pi, and shows whether each is working, waiting for permission
  or an answer, or done. It reads the status the agent reports itself through the
  [Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status)
  (OSC 7501) and sends a notification when one needs you while its pane is out of
  sight. Drag the **Agents** heading or its divider to resize the list, even
  when empty. Vibra remembers this height. Agents needing attention appear
  first. Each card shows the task, status, elapsed time, space and branch.
- **Activity.** Overview shows local memory, process counts, context and
  daily token counts. Open **Agents** to find a session waiting for input,
  or **Servers** to see listening ports by space.
- **Customization.** Command palette (`⇧⌘P`), quick open (`⌘P`), translucency
  over the macOS blur (switch it off in Settings → Appearance), a **Glass**
  interface style that frosts the window around your panes and lights the edges
  of cards, tabs, and menus, an accent outline on the focused pane of a split
  with the others dimmed, compact splits whose panes share one card, built-in
  themes plus Warp YAML or Ghostty themes in `~/.vibra/themes`, and **Keep
  Awake** to prevent sleep.

### Chat controls

The model button opens a searchable picker. Choose a provider on the left,
a model in the middle and a supported reasoning level on the right. You can
also type a custom model ID. **Default** lets the CLI choose. Codex models
come from its local catalog. Claude and Gemini use CLI aliases. Switching
providers in an existing conversation opens a separate chat.

| In the composer | Action |
| --- | --- |
| `@` | Find a file or folder in the current project |
| `@Artifact` | Request a design board in a tab next to the chat |
| `@Visualize` or `$visualize` | Request an interactive visual in the reply |
| `$` | Find a local skill for the selected agent |
| `/model` | Open the model and reasoning picker |
| `/side` or `/btw` | Start an independent chat beside this one |
| `/clear` | Start a fresh context on the next message and keep previous replies visible |

Use ↑ and ↓ to navigate suggestions and Tab or Return to choose one. Esc
closes the list. In the model picker, → moves to reasoning and ← returns
to the model list. File references are editable paths. Picking a suggestion
never sends the message. Hover over a previous prompt to copy it or add
it to the current draft. ⌘Z undoes the insertion.

### Images in a terminal

With an agent CLI in the foreground, paste an image with ⌘V or Ctrl+V, or
drag image files into the pane. Vibra shows up to six recent thumbnails.
Click to enlarge, use ← and → to switch images and press Esc to return.
The CLI still handles the attachment. A preview alone does not confirm
that the agent accepted it. Vibra keeps the previews in memory.

Terminal programs can also draw images directly with Kitty graphics.
⌘-click a rendered image to enlarge it. Only direct transmissions are
enabled. Terminal output cannot ask Vibra to read images from disk.

### Vibra Artifacts

In a **Codex, Claude or Gemini chat**, try *Show two ways to lay out the
checkout page. Let me change the spacing and test the primary action.*
Vibra tells the agent when an interaction can help on every turn, including
resumes and read-only chats. The agent decides when to use it. You can
specify an inline visual with `@Visualize` or a board with `@Artifact`.
Use **Open in canvas** to move an inline visual into a tab. For embedded
content, the first open carries over the widget's local state.

The first board opens in a new tab next to the agent.
If you've switched to another conversation, the tab opens in the background.
Updates reuse the canvas and leave your current tab selected.

- In **Board**, drag a frame to move it. Drag empty space, hold Space while
  dragging, or scroll to pan. Pinch or use ⌘-scroll to zoom. **Fit** or
  **F** shows all frames. **Arrange** resets their positions. Select with
  the arrow keys and press Return, or double-click a frame, to try it in
  **Preview**. Click the zoom percentage to center the selection at 100%.
- Each distinct title creates a frame. Ask the agent to keep the same title
  when revising it. **Version history** follows the selected frame.
  Choose **More actions → Duplicate frame** on an earlier version to
  compare it side by side with the current one.
  **More actions → Add reference image…** adds an existing PNG, JPEG or WebP.
  Click the image in Preview to mark a point, use arrow keys to adjust it
  and Delete to clear it. Coordinates are percentages from the top left.
- **Use selection…** shows the information the visual made shareable.
  **Continue with…** is available before a selection. Review the prompt,
  optionally include the source when it fits, and choose **Add to draft**,
  **Copy prompt**, or a new read-only draft for Codex, Claude or Gemini.
  A new draft has its own conversation. Vibra never sends a message or
  types into another terminal. Widget `privateContent` stays local.
- Click **Split with agent** to place the canvas beside the agent or
  Shift-click to put it below. Both directions are in **More actions**
  (•••). Choose **Move to tab** to give the canvas its own tab again.
- Drag the tab over another tab or to the edge of a pane to combine
  them. You can resize, rearrange, rename or zoom the pane as usual.
- To use a separate window, drag the tab or pane header outside Vibra,
  or choose **More actions → Move to separate window**. In that window,
  **Move to tab** returns the canvas to Vibra. **⌘D** and **⇧⌘D** split
  it beside or below the agent.
- Press **⇧⌘A** to switch between the artifact and its agent. **⌘W**
  closes the focused artifact without ending the conversation. To reopen
  it, press **⇧⌘A** in the agent, choose **Open board** or **Open artifact**
  below the terminal, or use the corresponding chat reply.

**Reopen a board after restarting Vibra.** Return to the chat and choose
**Open board** above the composer. In a terminal, resume the same agent
session in the original project directory. Use **Open board** below the
terminal or press **⇧⌘A**. The board stays closed until you open it or
the agent publishes another design. A text-only follow-up keeps the
previous designs available.

Chat boards come from retained replies since the last context reset.
For terminals with a session UUID supplied by a matching agent hook,
Vibra stores the most recent frames locally in
`~/Library/Application Support/Vibra/Boards/` (up to 12 frames and
8 MiB per index). Embedded publications include their source. Codex
file references require the original files to remain available.
The index excludes terminal output, manually selected files, widget
state and library permissions.

In a **Codex terminal**, ask for an interactive artifact with the
[Codex hooks](#optional-hooks) enabled. Vibra opens the canvas when a
verified hook delivers the thread's HTML. Codex can show a first draft
before finishing its reply by using `apply_patch` to create
`artifact-<slug>.html` in its granted visualization directory or
`~/.vibra/agent-work/<thread>/work/`. While the
canvas is visible, Vibra follows changes to the current thread file for
each frame. Project
outputs and links detected on screen require an explicit click.

- When a frame contains design variants, select it and use the picker or
  arrows beside the **Board** zoom controls. **Preview** opens on your choice.
  The picker inside the preview also supports the arrow keys and Enter.
- Switch between **Board**, **Preview** and read-only **Code** in the toolbar.
  The phone icon limits the preview to 390 px. Click the display icon
  to fit the canvas again. Hold Option and click an element in the
  preview to prepare a follow-up. Review it and
  choose **Add to draft** in chat or **Copy prompt** in the terminal.
  Vibra never sends these suggestions automatically.
- Click the version number to open **Version history** alongside the
  preview or code. In a narrow pane the list fills the canvas until you
  choose a version. Press **Esc** to dismiss the list. The selected
  version stays in view as new edits arrive. **Go to latest** resumes
  following updates. The board keeps up to 12 versions and 6 MiB of
  HTML across all frames per session, dropping older edits first.
  Reopening a saved board restores the latest design per title.
  Version history, frame positions and temporary selections last for
  the live session. Save a copy to keep a particular revision.
- Open **More actions** to copy the selected version's HTML or reload the
  latest draft (**⌘R**). In **Code**, you can also copy directly from the
  toolbar. In small splits, **More actions** includes controls that no
  longer fit on the toolbar.
- Choose **Save offline HTML…** (**⌘S**) to keep a standalone copy of the
  selected version. It excludes temporary interaction state, native
  controls and permission to load remote libraries.
- Press Esc inside the web content to return keyboard control to Vibra.

### Visualize from any local CLI

In a Vibra terminal, try the built-in examples without running an agent.

```sh
"$VIBRA_CLI" visualize demo
"$VIBRA_CLI" visualize demo chart
"$VIBRA_CLI" visualize guide
```

Any program that inherits the pane's Vibra environment can send a complete
snapshot through stdin. The CLI name does not need to be recognized.

```sh
"$VIBRA_CLI" visualize --title "Counter" <<'END'
<main data-vibra-width="390"><button id="count">0</button></main>
<script>
  const counter = document.getElementById("count");
  let count = window.openai.widgetState?.modelContent?.count || 0;
  counter.textContent = count;
  counter.onclick = () => {
    counter.textContent = ++count;
    window.openai.setWidgetState({modelContent:{count}});
  };
</script>
END

"$VIBRA_CLI" visualize --format chart <<'END'
{"title":"Sample build time","unit":"s","type":"line","labels":["Mon","Tue","Wed"],"series":[{"name":"App","values":[42,31,29]}]}
END

"$VIBRA_CLI" visualize --format image --title "Reference" < design.png
```

Charts support bars or lines, series toggles, point selection and a data
table. Use at most six series and 80 bar categories or 512 line samples,
within 128 KiB. Reference images are decoded locally, stripped of metadata
and scaled or compressed as needed. Input is limited to 32 MiB. The app
receives the image content, never a request to open a path.

**Help a terminal agent discover Visualize** in **Settings → Agents**.

- The [optional hooks](#optional-hooks) introduce Visualize to Claude Code
  and Codex at session start and refresh the guidance for relevant prompts.
  If tools are unavailable, a lead agent's completed Stop event can deliver
  explicit `vibra-artifact` and `vibra-chart` fences when the CLI includes
  the final reply. Simply printing a fence to the terminal does nothing.
- **Install skill** adds `~/.agents/skills/vibra-visualize/SKILL.md` for
  compatible clients, including [Gemini CLI](https://geminicli.com/docs/cli/skills/)
  and [OpenCode](https://opencode.ai/docs/skills/). Restart the agent.
  The CLI equivalents are `"$VIBRA_CLI" visualize setup`, `status` and
  `uninstall`. Vibra leaves edited and unrelated skills untouched.
- **Copy MCP config** supplies a JSON example for clients using `mcpServers`.
  The stdio command is `"$VIBRA_CLI" visualize mcp`. It advertises
  `vibra_visualize` and `vibra_chart`. Launch it in the originating pane
  with the inherited environment. Never store tokens in client settings.
  Clients with a different configuration format can use the same command.
- **Copy instructions** provides guidance for another client's own prompt
  configuration. A CLI needs a way to receive guidance and use tools.
  Vibra cannot inject instructions into an arbitrary process. Remote or
  sandboxed processes without the pane environment and local socket cannot
  publish through stdin or MCP.

Native chats accept up to four complete top-level Markdown fences in a
reply of up to 256 KiB. Use `visualize` or `visualize-wide` for inline
fragments, `vibra-artifact Screen name` for a board frame, and `vibra-chart`
for JSON data. A frame can set `data-vibra-width` and `data-vibra-height`
on its root. Height otherwise follows its content. See the
[authoring guide](src/infrastructure/automation/visuals/vibra-visualize/SKILL.md)
for state, variant carousels, adjustable design controls and follow-ups.

### Codex Visualize compatibility

Vibra uses installed Visualize styles and runtime assets when available.
Only a Codex chat can resolve a file reference in the original thread's
visualization directory under `$CODEX_HOME/visualizations`. Embedded
visuals stay in the conversation history for all three chat providers.

In a **Codex terminal**, click **Open artifact** even if the CLI
prints “Visualization unavailable on this device.” You can also ⌘-click
a Codex viewer link. Visible OSC 8 links and native Visualize references
work without hooks.

With `codex resume <thread-uuid>`, Vibra can offer the board before
the first hook. For older sessions it checks completed replies in the
last 16 MiB of the matching local thread for original Visualize files.
If you chose a conversation in the Codex resume picker without hooks,
**⇧⌘A** can recover files by a unique exact conversation title and
matching project directory. Title matching never links new publications
to a session.

With the [optional Codex hook](#optional-hooks) enabled, new interactive
zsh panes use `codex --no-daemon` for local Codex sessions on CLI versions
that support it. This keeps hooks in the pane's environment even if a
different terminal launched the shared Codex server. Other shells can use
`codex --no-daemon` or `codex --no-daemon resume` explicitly. The integration
preserves approval settings and leaves remote sessions, `codex agents`,
`codex exec` and your shell startup files alone.

The hook passes up to four thread references to the originating pane.
For a withheld link, **Open artifact** checks the current turn first.
If the next turn was interrupted or contained only text, it reopens
the previous board for that conversation. Vibra uses the session ID,
an explicit resume ID, or a unique exact Codex title. It recognizes
the terminal's ` | project` suffix only for the current directory.
Title-based recovery checks the original thread and directory before
opening its files. If a lookup fails, use **Try again** or **Choose
HTML file…** to select an original fragment up to 1 MB. Vibra never
picks a file by modification time.

Vibra runs HTML fragments up to 1 MB in an isolated WebKit frame.
Remote libraries are blocked by default. **Allow libraries** enables
supported hosts for that view. A visual cannot submit a message or type
into a terminal.

### Chat history and diffs

Vibra stores recent prompts, replies and thread IDs in
`~/Library/Application Support/Vibra/workspace.json`. Chat history is limited
to 80 turns per conversation and 8 MiB across conversations. The selected CLI
processes your prompts and handles its own authentication and thread history.
Expand the work summary to inspect reported actions and progress updates.
When the provider reports them, task and subagent counts appear alongside
the response. Tool arguments and raw tool results are omitted from this log.

A turn compares Git trees captured using a temporary index at the start and
end of the turn. Concurrent edits in the same repository can appear in that
diff. Vibra saves the tree IDs and a short list of files with each reply.
Git can eventually prune unreferenced objects, making older diffs unavailable.

### Optional hooks

Detection works without any setup. To get task titles, the model, and status from
Claude and Codex versions that do not report OSC 7501 yet, install the hooks from
**Settings → Agents → Install hooks**, or from a Vibra terminal.

```bash
"$VIBRA_CLI" agent setup
"$VIBRA_CLI" agent status
"$VIBRA_CLI" agent uninstall codex
```

This only adds Vibra's handlers to `~/.claude/settings.json` and
`~/.codex/hooks.json`, keeps your existing hooks, and does nothing outside a Vibra
pane. After installing the Codex hook, open Codex once and approve it in `/hooks`.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| `⌘N` / `⇧⌘O` | New space in the home folder / open a folder as a space |
| `⌘T` / `⇧⌘T` | New terminal / new chat |
| `⌘W` | Close the current pane or review |
| `⌘1`–`⌘9` | Go to tab 1–8 / the last tab |
| `⌥1`–`⌥9` | Go to space 1–8 / the last space |
| `⌃⌘[` / `⌃⌘]` | Previous / next space |
| `⌃⌘←` / `⌃⌘→` | Back / forward through navigation |
| `⌘D` / `⇧⌘D` | Split right / down |
| `⌥⌘` + arrows | Focus the neighboring pane |
| `⇧⌘↵` | Zoom or restore the pane |
| `⇧⌘A` | Switch between the agent and its artifact, or reopen the canvas |
| `⇧⌘P` / `⌘P` | Command palette / quick open |
| `⌘,` | Settings |
| `⌘B` / `⌥⌘B` | Toggle Spaces and Agents / toggle Files and Changes |
| `⌘F` | Search the terminal |

## Development

Requires macOS 14+, Xcode, and Rust 1.96 (pinned in `rust-toolchain.toml`).

```bash
./Scripts/fetch_ghostty.sh        # once: builds libghostty-vt inside .build/
cargo run                         # or: cargo run -- /path/to/project
cargo run --release               # to evaluate performance
./Scripts/verify.sh               # format, tests, Clippy, plist, and scripts
```

If a folder is named `agent`, pass it as `./agent` so it is not read as the hooks
subcommand.

To build `Vibra.app`:

```bash
./Scripts/package_app.sh debug --sign -   # development bundle, ad-hoc signed
```

### Releases

DMG packaging requires Python 3.11+ with pip. The packaging script installs
hash-pinned wheels in a temporary directory. It generates the Snake artwork
at 1× and 2×, then checks the Finder layout and application signature on a
read-only mount. To test the installer locally, run
`./Scripts/package_app.sh release --universal --dmg --sign -`.

A release needs a clean tree, the version in both `Cargo.toml` and `CHANGELOG.md`,
Sparkle downloaded with `./Scripts/fetch_sparkle.sh`, and `VIBRA_SIGNING_IDENTITY`
set to the full name of the Developer ID certificate:

```bash
./Scripts/release.sh 0.3.61 --dry-run
./Scripts/release.sh 0.3.61 --resume-dmg
```

The dry run signs and notarizes a universal DMG. Push the release commit
to `main` before running `--resume-dmg` to publish that exact image.
You can also run `./Scripts/release.sh 0.3.61` after pushing to build and
publish in one step. Stable releases update GitHub Latest and the signed
Sparkle feed in `docs/appcast.xml`. A `--prerelease` leaves the feed unchanged.

## Documentation

- [Architecture](docs/architecture.md): workspace responsibilities and the contracts for navigation, per-project isolation, and saving.
- [Ghostty integration](docs/ghostty.md).
- [Repository](docs/repository.md): history, pull requests, and issues.
- [GPUI patches](third_party/gpui/VIBRA_PATCHES.md): Vibra bundles GPUI 0.2.2 with a fix for Metal alpha compositing.

## License

MIT. See [NOTICE.md](NOTICE.md) for dependencies and acknowledgments.
