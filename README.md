# Vibra

A native macOS development workspace written in Rust with GPUI. It brings
persistent terminals, native chats, spaces, Git diffs, pull request review, and AI
agent tracking into a single window.

![Vibra](docs/vibra-workspace.png)

## Install

Download the latest `Vibra.dmg` from [tryvibra.dev](https://tryvibra.dev) or
[Releases](https://github.com/rubenrca/Vibra/releases/latest).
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
- **[Vibra Artifacts](#vibra-artifacts).** Build an interactive HTML preview
  in a tab next to Codex or split it beside the agent. Point to an
  element for a follow-up, compare drafts and save the version you want.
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
| `@Artifact` | Ask Codex to build an interactive HTML artifact in a new tab |
| `@Visualize` or `$visualize` | Request an interactive visualization in a Codex chat |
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

Try `@Artifact Build an interactive spending dashboard with sample data`
in a **Codex chat**. Ask for a change in the same conversation to keep
working on the canvas. You can also open an existing visualization with
**Open in canvas**. The first preview opens in a new tab next to the agent.
If you've switched to another conversation, the tab opens in the background.
Updates reuse the canvas and leave your current tab selected.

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
  it, press **⇧⌘A** in the agent, choose **Open artifact** below the
  terminal or use the corresponding chat reply.

In a **Codex terminal**, ask for an interactive artifact with the
[Codex hooks](#optional-hooks) enabled. Vibra opens the canvas when a
verified hook delivers the thread's HTML. Codex can show a first draft
before finishing its reply by using `apply_patch` to create
`artifact-<slug>.html` in its granted visualization directory or
`~/.vibra/agent-work/<thread>/work/`. While the
canvas is visible, Vibra follows changes to that thread file. Project
outputs and links detected on screen require an explicit click.

- Switch between **Preview** and read-only **Code** in the toolbar.
  The phone icon limits the preview to 390 px. Click the display icon
  to fit the canvas again. Hold Option and click an element in the
  preview to prepare a follow-up. Review it and
  choose **Add to draft** in chat or **Copy prompt** in the terminal.
  Vibra never sends these suggestions automatically.
- Click the version number to open **Version history** alongside the
  preview or code. In a narrow pane the list fills the canvas until you
  choose a version. Press **Esc** to dismiss the list. The selected
  version stays in view as new edits arrive. **Go to latest** resumes
  following updates. The canvas keeps up to 12 versions and 6 MiB of
  HTML in memory per session. Live artifact tabs and their version history
  last for the agent session. Save a copy before ending the session.
- Open **More actions** to copy the selected version's HTML or reload the
  latest draft (**⌘R**). In **Code**, you can also copy directly from the
  toolbar. In small splits, **More actions** includes controls that no
  longer fit on the toolbar.
- Choose **Save offline HTML…** (**⌘S**) to keep a standalone copy of the
  selected version. It excludes temporary interaction state, native
  controls and permission to load remote libraries.
- Press Esc inside the web content to return keyboard control to Vibra.

### Codex Visualize

In a **Codex chat**, try `@Visualize a weekly expenses chart with sample data`.
Vibra uses the installed Visualize assets when available. It resolves
Codex content references within the current thread's visualization directory
under `$CODEX_HOME/visualizations`. In **Read only**, Codex can return the
same fragment inside a `visualize` or `visualize-wide` code fence. The
fragment stays in the conversation history. Only Codex chats receive
these instructions. Use `/clear` if a resumed conversation remembers
an older chart format.

In a **Codex terminal**, click **Open artifact** even if the CLI
prints “Visualization unavailable on this device.” You can also ⌘-click
a Codex viewer link. Visible OSC 8 links and native Visualize references
work without hooks.

With the [optional Codex hook](#optional-hooks) enabled, new interactive
zsh panes use `codex --no-daemon` for local Codex sessions on CLI versions
that support it. This keeps hooks in the pane's environment even if a
different terminal launched the shared Codex server. Other shells can use
`codex --no-daemon` or `codex --no-daemon resume` explicitly. The integration
preserves approval settings and leaves remote sessions, `codex agents`,
`codex exec` and your shell startup files alone.

The hook passes the final Visualize reference to the originating pane.
For a withheld link without a live result, clicking the button looks up
the latest completed turn using the session ID, an explicit resume ID,
or a unique exact title from the Codex index. Vibra checks the thread
and working directory before using the reference. If it cannot identify
the result, **Choose HTML file…** lets you select an original fragment
up to 1 MB. The viewer never picks a file by modification time.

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
**Settings → Agent activity → Install hooks**, or from a Vibra terminal:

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

A release needs a clean tree, the version in both `Cargo.toml` and `CHANGELOG.md`,
Sparkle downloaded with `./Scripts/fetch_sparkle.sh`, and `VIBRA_SIGNING_IDENTITY`
set to the full name of the Developer ID certificate:

```bash
./Scripts/release.sh 0.3.60 --dry-run
./Scripts/release.sh 0.3.60
```

A stable release builds the universal DMG, signs and notarizes it, signs the
appcast, publishes to GitHub as Latest, and updates `docs/appcast.xml`. A
`--prerelease` does not touch the Sparkle feed.

## Documentation

- [Architecture](docs/architecture.md): workspace responsibilities and the contracts for navigation, per-project isolation, and saving.
- [Ghostty integration](docs/ghostty.md).
- [Repository](docs/repository.md): history, pull requests, and issues.
- [GPUI patches](third_party/gpui/VIBRA_PATCHES.md): Vibra bundles GPUI 0.2.2 with a fix for Metal alpha compositing.

## License

MIT. See [NOTICE.md](NOTICE.md) for dependencies and acknowledgments.
