# Changelog

## 0.3.62 — 2026-12-28

- Switch designs with the picker or arrows beside the Board zoom controls. Preview opens on your selection, and its picker now responds reliably to clicks.
- Reopen a design board after restarting Vibra. Return to the chat or resume the same terminal agent session in its original project, then choose Open board or press ⇧⌘A.
- In Codex, Open artifact can recover your board after an interrupted or text-only follow-up. If the lookup fails, choose Try again or select an HTML file.

## 0.3.61 — 2026-12-28

- Explore interactive prototypes and charts in Codex, Claude and Gemini chats. Agents can now offer a visual when it helps, even if you don't mention Visualize.
- Compare designs on a board, arrange frames and double-click one to try it. Duplicate an earlier version or mark a point on a reference image to show what you want to change.
- Adjust design controls and review the choices you want to share before adding them to an agent's draft.
- Publish from a local CLI in a Vibra terminal. Open Settings → Agents to set up hooks, install the Visualize skill or copy the MCP configuration.
- Try the new Snake installer. Drag Vibra to Applications to install it.

## 0.3.60 — 2026-12-23

- Type @Artifact in a Codex chat to build an interactive HTML preview in a new tab. Split it beside the agent, move it to a separate window, or press ⇧⌘A to switch between the two.
- Preview your artifact at phone width, inspect the code, and revisit earlier versions. Option-click an element to draft a follow-up or press ⌘S to save the selected version as an offline HTML file.
- Start a chat or terminal from the simplified shortcuts in an empty Space. Hover over the dots to reveal Snake and click to play.

## 0.3.59 — 2026-12-20

- When you restore a workspace, hidden terminals wait until you open their tabs to start their shells. Sessions that are already running continue in the background.
- Scroll through long chats without losing your place as older messages drop out of history. You can also cancel a turn while Vibra is still checking Git.
- Keep draft review comments when filtering pull requests or switching commits. If you toggle Viewed several times, Vibra keeps your last choice.
- See consistent Git status in Files, Changes, and the status bar. Diffs now refresh when you stage or unstage changes, even if the file on disk stays the same.
- Reduce background activity by checking GitHub only when Repository or Changes is visible and pausing Activity updates when you switch away.

## 0.3.58 — 2026-12-18

- Spot the program running in each terminal by its icon. New terminals keep the classic prompt icon until you run a program.
- Tell Agents and Spaces apart with refreshed icons and tiles.
- Enjoy a new background in empty Spaces and updated visuals in Snake.

## 0.3.57 — 2026-12-17

- Look for the new handwritten V on a black background in the Dock and Finder.
- Explore chat, terminals, and code review in the interactive workspace demo at tryvibra.dev.

## 0.3.56 — 2026-12-17

- Press ⌘T to open your usual shell or ⇧⌘T to start a chat with Codex, Claude Code, or Gemini. Choose a model and access level, attach files, and review the changes from each reply.
- Keep project folders in Spaces and running sessions in Agents. Drag the Agents divider even when the list is empty. Tabs stay above the workspace as you resize or hide either sidebar.
- Review the last agent turn, local edits, or a branch comparison in Changes. Open commits from the graph or jump to the current pull request. The panel no longer stages, commits, or pushes files.
- Preview images pasted or dropped into an agent terminal. Click a thumbnail to enlarge it and use the arrow keys to browse recent images. Terminals also support direct Kitty graphics.
- View Codex Visualize results in chat and in the terminal. Click View visualization to reopen a result from the current conversation even when the CLI hides its link.
- Browse history, pull requests, and issues in Repository. Use Activity to find agents waiting for input, inspect local servers, and track memory and context. Vibra no longer polls subscription quotas.
- Choose Glass in Appearance for a frosted window, or use compact splits to share a single frame. The focused pane stands out, and terminal background colors now extend to the pane edges.

## 0.3.55 — 2026-12-05

- Let Activity scroll to its end, so the sections below Subscriptions can be reached when they do not fit the window.

## 0.3.54 — 2026-11-16

- Keep subscription quotas readable after a CLI's stored session expires: Vibra now asks the CLI itself (Claude, Codex, or Grok) for its quotas, which renews its own login, instead of showing "The session expired" until that CLI runs again. No prompt is sent and no hooks run.
- Open Activity from the usage chips instead of a modal: it gains a Subscriptions section with a card per provider showing its plan, when it was read, each quota with its bar and reset, its balances, and the refresh control.
- Keep the usage hover card within the strip that holds the chips, so in a sidebar it takes the sidebar's width.
- List quotas as session, day, week, and month windows first, then the ones scoped to a model, then spend and balances. Show a failed reading as a tinted note, and color the "Updated" line as a warning instead of an "Outdated" badge.
- Spin the refresh icon only for a reading someone waits for; the 30-second poll no longer flips every card to "Checking quotas…".
- Keep a space's name on one line in the Spaces list, in agent cards, and while dragged, ending it with an ellipsis when it does not fit.

## 0.3.53 — 2026-11-11

- Fade the Changes graph's foot into whatever shows behind the panel, so it no longer ends in a dark band when the desktop shows through the window.

## 0.3.52 — 2026-11-11

- Add ten workspace presets after Midnight in Appearance: Harbor, Moss, Ember, Orchid, Tidepool, Dune, Rosewood, Glacier, Arcade, and Ink, each with a dark and a light tone. A preset paints the window, cards, ink, and accent in its hue, and ships its own code colors and Markdown headings and links.
- Retire Cinder, Violet, and Bloom; a saved choice moves to Ember, Orchid, and Rosewood.
- Let the desktop show through the window in dark themes only, since it washes light ones out, and slightly more than before.
- Keep a space's name on one line in agent cards instead of painting it a letter per line.

## 0.3.51 — 2026-11-11

- Render pull requests and issues in Repository as GitHub does: tables with sized columns, collapsible details, GitHub's HTML, alerts such as NOTE and WARNING, and links for bare URLs, #123, and @user. Images show as links to them.
- Keep the right sidebar beside Repository and Activity: it stays as it was, and its toggle and the Explorer and Changes tabs work there without leaving the tab.
- Hide Keep Awake with the right sidebar instead of moving it to the left sidebar's foot.
- Center the usage chips in their strip, with larger provider marks.
- Bring back the left sidebar's dividers as lines that fade out toward both ends.
- Never cut a space's name short in the sidebar: the branch gives way first, and a long name wraps.
- Keep a space lit while its Repository or Activity tab is in front.
- Fade the Changes graph into the frame at its foot.

## 0.3.50 — 2026-11-11

- Add Activity under Repository: a read-only monitor of what runs for your spaces. Tiles show the servers listening and the memory in use, the agents and what they need, the fullest agent context, each subscription's five-hour and weekly windows, and today's tokens beside the last seven days. Each space lists its ports (a click opens localhost), its terminals' memory, and its agents with their task, state, and context; servers and agents running outside Vibra are grouped by repository.
- Open Repository as a tab of its space, after its terminals, closed with ⌘W or its menu and counted by ⌘1–⌘9. History, Pull requests, and Issues move into a segmented control at the top of its list.
- Mark spaces with a drop and spreading rings, placed and colored by the space's name; the rings move while its agents work and faster while one needs you.
- Rest an empty space on a quiet field with a snake playing by itself; click it to play Snake on the whole card. The high score is kept.
- Drop the tabs' buttons and the panes' headers: right-click for the menu and ⌘W to close, and drag a pane by the strip along its top edge.
- Reach the cards to the window's bottom edge: the usage group sits at the left sidebar's foot and the branch and Keep Awake at the right one's.
- Show a bare prompt on a terminal's tile instead of a framed icon.

## 0.3.49 — 2026-11-06

- Keep a space open when its last terminal closes: it stays in the sidebar with its folder, name, and pin, and ⌘T opens a new terminal there. Close space closes an empty space without asking.

## 0.3.48 — 2026-11-06

- Put History, Pull requests, and Issues in the titlebar as tabs, in place of the Repository title, and float the task list and the selected task as two cards whose gap resizes the list.
- Redo the pull request page: a tinted state pill, branches and labels as chips, the merge box, comments, and the comment composer as cards, and commits grouped by day.
- Show Files with one toolbar and its changed files as a tree by folder, and open a commit under a single header with a plain way back, its neighbors, and the review's controls; only commits with many files list them beside the diff.
- Render Markdown lists with real bullets, numbers, and checkboxes whose wrapped lines hang under the text, and set inline code in the monospaced font instead of the link color.
- Move Settings onto the frame like the rest of the app, with the global sidebar's rows, the page on a card, and matching cards, switches, buttons, and steppers.
- Open the usage hover card only once the pointer rests on a provider, and make it and the Usage modal more compact; the modal now scrolls instead of covering the window.
- Truncate long names and paths with an ellipsis instead of clipping them mid-character.

## 0.3.47 — 2026-11-04

- Show subscription usage in the status bar as each provider's mark and the share used of whichever of its five-hour and weekly windows is closer to its limit, in place of the rings and the provider's name.
- Redo the quota hover card and the Usage modal: each provider leads with its agent tile and a line with its plan and when it was read, every subscription gets a card of its own in the modal, failures show as tinted notes, and an outdated reading gets a badge.
- Leave the titlebar blank instead of showing Vibra when no space is open.

## 0.3.46 — 2026-11-04

- Float every pane, review, and the Repository page as a rounded card on a single frame: the titlebar, sidebars, the gaps between panes, and the status bar now share one tone, a step off the terminal in every palette. Each pane has a header with its title, folder, and split, zoom, and close buttons.
- Lift the selected tab off the frame and lead every tab with its agent's mark on a tile in the agent's color, with the tab's other panes stacked behind it. Focusing another pane shuffles the tiles and rolls the title. The selected tab's menu can also close the whole tab.
- Give Explorer and Changes, the Repository and pull request tabs, and the segmented controls the same tab style, and show spaces and the sidebar's Agents cards with the same tiles. Agent cards now fit on two lines.
- Show subscription usage in the status bar instead of the sidebar footer.
- Remove the Agent activity page and the Repository shortcuts menu.

## 0.3.45 — 2026-11-02

- Keep text readable on hovered and selected rows in every palette, and give primary buttons and accent chips labels with at least 4.5:1 contrast. Light palettes such as Tokyo Night, Ayu, Everforest, Nord, Solarized, and Rosé Pine get a slightly deeper accent.
- Fade dimmed terminal text toward its background, so it no longer looks heavier than normal text on light palettes.
- Turn the IDE button into a split button beside the right panel toggle: its icon opens the folder in the IDE you last picked, and the chevron lists the installed IDEs. The file search button in the Workspace header is gone; ⌘P still opens the finder.
- Refine the quota hover card and modal: figures keep their width as they count, quotas near their limit read in semibold, the hover card shows each provider's mark, and the refresh icon turns while quotas are checked.
- Fix a clicked space opening a reorder gap on the next drag, such as resizing Agents or dropping a file from Finder.

## 0.3.44 — 2026-11-02

- Show every file in a diff as a card: a header with the folder muted before the file name, a New, Deleted, Renamed, or Conflict label, and its line counts with a diffstat. Changed lines carry a colored edge and a + or − column, and the words that changed within a line get a stronger tint unless the whole line was rewritten. Folds keep their arrows in the gutter, and hunk headers show the enclosing scope.
- Highlight Markdown, with fenced code colored in its own language, keys in JSON, YAML, and TOML, HTML and XML tags and attributes, and C, C++, Java, Kotlin, C#, Ruby, PHP, SQL, Lua, and Dockerfiles. Code blocks in pull request descriptions and comments are highlighted too.
- Open a commit from Repository → History as a full page with a back button, newer and older navigation, its pull request and GitHub links, and its changes beside a file list. J and K select a row of the graph and Enter opens it; on the page, J and K step through commits, ] and [ through files, and Esc goes back.
- Give the command palette, prompts, and the terminal's paste and clipboard confirmations one dialog style, with focus rings, shortcuts drawn as keycaps, and actions you can click.
- Shorten the Spaces and Agents empty states to one line.

## 0.3.43 — 2026-10-29

- Replace projects with spaces. ⌘N opens a terminal in your home folder in a new space, and the space follows its selected terminal: cd into a repository and it takes that repository's name, branch, Explorer, and Changes. Rename a space to keep its name, or clear the name to follow the folder again. ⇧⌘O still opens a folder as a space.
- Keep a space only while it has terminals: closing its last one closes the space, and spaces without terminals, including projects from earlier versions, are not restored. Scratch and ⌥⌘T are gone; a Scratch terminal you had becomes a space.
- Show every agent in an Agents list under the spaces, with the same card as before plus its space and how long it has been in its state. Agents that need you come first. Drag the list's top edge to resize it; Vibra remembers the height.
- Fix settings that failed to load, and stopped saving, when they held a Repository tab written by a development build.

## 0.3.42 — 2026-10-26

- Rename Review to Repository and give History, Pull requests, and Issues their own tabs.
- Explore the commit graph across all branches or the current branch, with branch and tag labels, pull requests, authors, dates, and commit IDs. Select a commit to see its changes; use J and K to move between commits and Escape to close the detail.
- See what each pull request is waiting for, including failing checks, requested changes, conflicts, or review. Pull request details have a compact header, a branch menu for local Git actions, full-width files with review controls, and a conversation timeline.
- Keep branch lanes connected to their base in History and the workspace graph, distinguish local and remote refs, and match pull requests to local branches even when their heads have moved.
- Remove the former Repository Git client tab and its stash, tag, and remote branch listings.

## 0.3.41 — 2026-10-22

- Add a Transparency switch in Settings → Appearance. Turn it off to replace the translucent window, menus, and popovers with solid backgrounds; it applies immediately and Vibra remembers it.

## 0.3.40 — 2026-10-21

- Read agent status straight from the agent: Vibra answers the Program Status Protocol (OSC 7501), so Claude Code, Codex, Grok, and pi report when they work, wait for a permission or an answer, or finish, with no hooks installed. Pressing Esc or hitting an API error no longer leaves a Claude pane stuck on Working.
- Recognize agents launched through a wrapper such as `caffeinate -i claude`, `npx @openai/codex`, or `op run -- claude`, and agents that name themselves in their status reports.
- Sharpen status for agents that do not report it: OSC 9;4 progress counts as work, the title glyphs of Claude Code and Gemini CLI set Working, Idle, or Waiting, and the desktop notifications they request (OSC 9 and OSC 777) reach you when their pane is out of sight.
- Complete the Claude hooks with API errors, failed tools, manual /compact, questions, and plan approvals, writing only the events the installed Claude release accepts. A compaction no longer shows the agent as Idle mid-turn, and agents no longer wait for Vibra to draw before continuing after a hook.

## 0.3.39 — 2026-10-21

- Add Repository as the first tab in Review: a Git client for one project with local changes and Stash changes, branches with their tracking, pull request and the commits the base lacks (Switch, Pull, Push, Create pull request, Delete), remote branches, worktrees, stashes (Apply, Pop, Drop), tags, and the project's open pull requests. Fetch and Refresh sit in the bar, and destructive actions ask first.
- Group GitHub pull requests into Needs your review, Created by you, Assigned to you, and the rest, each collapsible. Every pull request shows its line counts, CI, review decision, conflicts, and where it lives locally (Checked out, Local, or Worktree).
- Open pull requests on their merge status, with Update branch and active auto-merge in Summary. Add a Commits tab with CI per commit, and bring GitHub's Viewed checkbox, published review threads, and Since last review to Code. Line comments go to the agent or post as a GitHub review: Comment, Approve, or Request changes.
- Check out a pull request in the project folder, or open it in a worktree under `~/.vibra/worktrees` without touching the current branch. Push, pull, switch back to the base, or clean up the branch and worktree after the merge. Merge confirmations warn about failing checks, requested changes, conflicts, or a branch that fell behind.
- Drive Review from the keyboard: J and K move through the list, 1–4 switch tabs, ] and [ jump between files, V marks a file viewed, and ? lists every shortcut.
- Hover a provider's rings in the sidebar footer for a card with its quotas, bars, and reset times. It animates in, glides between providers, and stays open while the pointer is over the footer; clicking still opens the full usage modal.
- Keep every theme legible: built-in, product, and user themes lift text, status, Git, and diff colors to a minimum contrast by changing only their lightness, and authentic ANSI colors stay untouched. Moss gets a jade accent and Bloom a coral danger color.

## 0.3.38 — 2026-10-20

- Move subscription usage into the sidebar footer: one line of providers, each a pair of concentric rings (session outside, week inside). Hover for the quota windows and reset times; click for a modal with every subscription and the manual refresh. The status bar no longer shows usage.
- Open context menus on projects, agent cards, and the empty sidebar list beside the sidebar, level with the clicked row. The usage modal rises from the footer chip that was clicked and no longer dims the window.
- Remove the back and forward arrows from the titlebar. ⌃⌘← and ⌃⌘→ and the Back and Forward menu items still work.

## 0.3.37 — 2026-10-13

- Add Scratch, a terminal outside every project. Open it from the sidebar under Review or with ⌥⌘T, and press ⌥⌘T again to return. It has the usual tabs, panes, and shortcuts; new tabs start in the current tab's folder, and Explorer, Changes, and the branch follow the selected terminal.
- Recognize agents that run as interpreter scripts, such as Gemini CLI under Node.
- Steadier agent status: prompts and spinners count only in the agent's footer, Idle and Waiting wait a moment before showing, and an agent keeps its identity when other agents' names scroll past.
- Agents show as Working again after a tool finishes, including answered permission prompts. Hooks installed by an older Vibra are updated at launch.
- Explorer ignores `~/Library` and hidden folders when watching the home folder.

## 0.3.36 — 2026-10-13

- Show agents in the sidebar as cards with the agent and its status (Working, Waiting, Permission, Idle), the task title, and the branch the project has checked out.
- Reorder the status bar: agents and Review sit on the left; the branch, subscription usage, and Keep Awake sit on the right.
- Even out status bar icon sizes: redraw the Keep Awake cup, shrink provider marks, and drop the sparkles placeholder while usage loads.

## 0.3.35 — 2026-10-11

- Add Keep Awake to the status bar: a coffee toggle that prevents display and idle system sleep, on battery or plugged in. It turns off when clicked again or when Vibra quits, and starts off every session. While on, it shows as a lit "Awake" pill.
- Remove unread counters and dots from Review and Activity; events stay in the history and still open their terminal.

## 0.3.34 — 2026-10-03

- Rename Inbox to Review across navigation, the status bar, settings, and the command palette.
- Remove Notes and Automations. Vibra no longer reads or writes `library.json`; an existing file is left untouched on disk.
- Nest agent sessions under their project in the sidebar with an indent and a guide line, so agents running in several projects are easier to tell apart.
- Keep a terminal's failure state visible and clean up sessions whose shell failed to start.
- Preserve the login shell environment when running POSIX commands, including `gh` and commit message generation launched from Finder.
- Bound Git queries and agent tracking I/O, and match agent process names on word boundaries so names like `mongoose` no longer register as Goose.
- Stabilize theme resolution and previews in Appearance settings.

## 0.3.33 — 2026-09-28

- Switch projects with numbered keyboard shortcuts (⌥1–⌥9, last project on ⌥9).
- Stop macOS from repeatedly asking to authorize Vibra for the "Claude Code-credentials" Keychain item. Subscription quotas now read the Claude CLI session through the system `security` tool, which the CLI already trusts.

## 0.3.32 — 2026-09-27

- Move Settings into a dedicated workspace page with General, Appearance, Agents, Privacy, and Inbox sections, back/forward navigation, theme previews, and automatic saving.
- Refine the command palette and quick-open styling while preserving keyboard routing over Settings.
- Show detected agent sessions beneath each project without indentation, with live status, task names, and direct navigation to their terminals. Keep idle agents visible between turns and account for session rows when reordering projects.
- Add a close button to the error banner. Dismiss current messages while preserving save protections and allowing new errors to appear.

## 0.3.31 — 2026-09-27

- Redesign Inbox details with a persistent pull request header and Summary, Code, and Checks tabs. Default to the active project's open issues and pull requests, with closed and merged work available through filters.
- Reuse the Workspace diff viewer in Inbox, including syntax highlighting, Unified/Split layouts, wrapping, sticky file headers, shared text preferences, and expandable full-file context. Review comments prepare an editable agent draft.
- Preload Inbox feeds and restore the last successful list while refreshing GitHub and Linear. Preserve visible tasks when a provider cannot be reached.
- Show added and removed line counts beside projects, and improve tab and project dragging with matching previews, animated insertion gaps, and Escape to cancel.
- Refine the subscription quota popover, translucent borders, terminal padding, and alignment of Git controls.
- Merge concurrent settings updates without overwriting unrelated preferences from another Vibra instance, and preserve recovery copies when the settings file cannot be safely updated.

## 0.3.30 — 2026-09-27

- Reorganize the workspace around global Search, Inbox, Notes, Automations, and Settings, pinned projects, and a right panel with Explorer and Changes. Add project agent indicators, back/forward navigation, and a status bar with the branch, active agents, and unread events.
- Keep one row of tabs per project: ⌘N and ⌘T open tabs, earlier sessions merge into the project's tabs on load, and automations and Create PR open visible tabs. ⌃⌘[ / ⌃⌘] move between projects.
- Reorder terminal and review tabs by dragging, drop terminal tabs onto other tabs or terminal content to create directional splits, and detach panes back into tabs without restarting their processes. Preserve nested layouts and the review's position in numbered shortcuts.
- Give split panes a drag grip, agent and title, and enlarge, restore, and close controls. Double-clicking the header or pressing ⇧⌘↵ toggles zoom; pane focus stays visible through zoom and full-tab reviews.
- Rebuild Inbox with GitHub issues and pull requests, Linear tasks, a resizable list, connection tabs, persisted filters, Markdown discussion and comments, and related agent sessions. GitHub stays scoped to local project remotes.
- Add PR Summary, Code, and Checks views, GitHub Actions job logs, repair drafts, confirmed PR lifecycle actions, and a reusable Ask terminal. Prepare editable task drafts before launching an agent in the selected project.
- Keep local agent activity in Inbox, including unread events when an agent finishes, asks for permission, or waits for an answer in another pane. Opening an event reveals its terminal even when it was hidden by zoom.
- Add per-project Notes that save to library.json and paste into the project's terminal without submitting the text. Add manual, hourly, daily, and weekday Automations that run in visible tabs while Vibra is open; scheduled runs preserve focus and report to Inbox.
- Show Claude Code, Codex, and Grok Build subscription usage in the status bar, with quota windows, reported balances, reset times, manual refresh, rate-limit handling, and stale-data indicators. Use each CLI's current login without storing or changing its credentials.
- Redesign Changes with staging controls, Commit, Commit and push, Amend, Fetch, Pull, Push, Create PR, agent-generated commit messages, and a collapsible commit graph. Keep asynchronous Git results scoped to their original project.
- Open reviews as persistent central tabs or resizable panes beside a terminal. Switching terminal tabs, panels, or Inbox preserves the review; ⌘W closes it without closing the terminal process.
- Open Explorer and quick-open files in read-only tabs, including text files outside Git repositories, with line numbers, syntax highlighting, copying, and reload. Show diffs for changed files and offer Open in App for unsupported formats.
- Add Explorer file and folder creation, collapse-all, and refresh controls. Validate nested paths, clear stale rows on project changes, and cancel dismissed quick-open searches.
- Fold unchanged diff lines into expandable “N unmodified lines” bars, add expand/collapse-all controls, and use a single line-number column in unified layout.
- Standardize app-owned UI text in English, restore missing SVG icons, improve sidebar keycaps and tooltips, refine the Midnight palette, and apply 12% base transparency over native macOS blur while keeping text and icons opaque.
- Serialize workspace, settings, notes, and automation saves, including final saves on close. Preserve manual pane names and automation labels across agent restarts, prevent actions from reaching another project's terminal, and pause automations when their project is removed.

## 0.3.29 — 2026-09-23

- Fix a crash when expanding or collapsing a previously loaded Git diff in unified and split layouts.

## 0.3.28 — 2026-09-23

- Rebuild the Git review as one virtualized list: every file, hunk, and line shares a single scroll, the current file's header stays pinned until the next one pushes it away, and files fold open and shut with a short animation.
- Add a split (side-by-side) layout and long-line wrapping, both remembered. Without wrapping, horizontal scrolling moves only the code, in sync across files and both columns, while line numbers stay in place.
- Add line review comments: hover a line, press +, and send all comments to the agent's terminal as one prompt that is pasted but not submitted.
- Add a Latest turn scope that shows what changed since an agent last started working in the repository, captured without touching the index, refs, or stash.
- Highlight diffs with the whole old and new files as context, so block comments and strings opened outside a hunk color correctly.
- Add a separate text size for the Git diff in Settings › Appearance.
- Prevent stale Kitty key-release sequences from reaching the shell after an agent exits.
- Harden workspace persistence, terminal input, automation, and release validation, and update GPUI's layout dependencies.

## 0.3.27 — 2026-09-21

- Add a quiet + beside each folder chevron to create a new tab in that folder.
- Show added-line counts for untracked files in Git changes without opening the diff. Binaries and files larger than 8 MiB stay uncounted until the full diff is opened.
- Stop treating Grok's always-approve footer as a waiting prompt, while still detecting real permission requests.

## 0.3.26 — 2026-09-17

- Refine session metadata with compact, consistently sized agent marks alongside project context, keeping folder-based project groups and Git details.
- Unify translucent window backgrounds, menus, tooltips, and dialogs with the active theme, and soften modal overlays.
- Correct sidebar content widths and titlebar alignment, and keep terminal tab labels centered with room for status indicators and shortcuts.
- Prevent long labels, search queries, and messages from overflowing compact panels, and keep settings controls and icons from shrinking.
- Align file and Git status icons and use consistent chevrons in the file tree and diff headers.

## 0.3.25 — 2026-09-16

- Organize sessions under persistent folder-backed projects, with native folder selection, collapsible headers, and drag ordering.
- Refine the projects sidebar with single-line headers, compact session typography, soft borderless selection, and inline agent and Git metadata. Show session activity as a dot and text, with full details available in tooltips.
- Align project and session rows to shared bounds and reveal a compact session menu on hover, keeping the current agent and Git information.
- Remove the sidebar's bottom Add Project button; project creation remains available from the menu, command palette, and keyboard shortcut.
- Apply a 6% base transparency over the native macOS blur across the window, sidebars, titlebar, and terminal, keeping text and icons opaque and rounded corners covered.
- Vendor GPUI 0.2.2 with corrected Metal alpha compositing so overlapping surfaces retain their transparency.
- Remove the persistent bottom console and its shortcut; use terminal tabs and split panes within project sessions.
- Expand or collapse projects from the whole header, keep the chevron at the right edge, and show project names without folder paths.
- Create sessions, tabs, and panes at the project root; keep Files, Git, and quick open scoped to that folder across terminal directory changes.
- Preserve projects after their last session closes, and migrate existing sidebar spaces with a backup of the original workspace. Mixed-folder and empty spaces can be associated with a folder explicitly.
- Encode queued terminal keyboard input after processing shell mode resets, preventing stray Kitty sequences and preserving typed text when returning from terminal applications.

## 0.3.24 — 2026-09-16

- Detect Git from Homebrew and other common install paths when Vibra is launched from the Dock, instead of treating Apple's Xcode git stub as a missing repository.
- Stop the Git panel from flashing "Reading repository…" on background polls after the first lookup.

## 0.3.23 — 2026-09-12

- Click a commit in Git History to review its changed files and diffs, with the first file expanded and a Back to history action.
- Keep commit diffs pinned to saved revisions so later commits and staged, unstaged, or untracked files do not affect the review.
- Support initial and empty commits, compare merge commits with their first parent, and handle binary files and filenames with special characters.

## 0.3.22 — 2026-09-11

- Paint popular terminal palettes with their authentic ANSI colors instead of synthesizing them from chrome accents.
- Expand the bundled picker with Catppuccin Frappé/Macchiato, Tokyo Night Storm/Moon, Flexoki, Horizon, Oxocarbon, Kanagawa Dragon, Rosé Pine Moon, Gruvbox Hard, Palenight, Vesper, and Ayu Mirage.
- Load Warp YAML and Ghostty themes from `~/.vibra/themes`, pair light/dark files when possible, and filter the picker by typing.
- List files inside untracked directories instead of collapsing them, refresh Branch changes from Git polls and file events, and restore English labels in the Git panel.

## 0.3.21 — 2026-09-09

- Lay out split terminals as a bento grid: each pane is its own rounded card, selected by click, with the accent on the focused surface only.
- Compare local and remote branches from Git review without a separate refresh button.
- Reorganize workspace modules and share cheaper Git and file updates.

## 0.3.20 — 2026-09-07

- Name sidebar tabs from Claude and Codex prompts using installed hooks; persist short task titles, preserve manual names, and keep the previous title for brief acknowledgements.
- Improve diff scrolling, terminal tab titles, and IDE launcher icons.
- Hide the terminal scrollbar and sidebar resize indicator, and refine rounded terminal tabs.
- Remove iPhone remote control, pairing, terminal sharing, and the associated client, services, and dependencies.

## 0.3.19 — 2026-09-06

- Remove the project-name header from the file tree to leave more room for files.
- Simplify the staged changes separator with a compact label and count.

## 0.3.18 — 2026-09-06

- Expand Git review to use the workspace area, with updated navigation and roomier inline diffs.
- Restore the native window position and fit it to the available display area when reopening Vibra.
- Organize workspace settings, agent activity, and remote sessions into focused modules.
- Simplify file icons and Git status indicators while preserving the file tree behavior.

## 0.3.17 — 2026-09-05

- Add encrypted iPhone terminal control on the same local network, with QR pairing, Mac approval, and explicit sharing per terminal. No hosted relay or additional account is required.
- Preserve device pairing across Mac restarts and improve reconnects, interrupted pairing, and pending input cleanup.
- Complete the Ghostty terminal migration and organize app settings.
- Remove the Servers panel, background port scanning, and obsolete relay code.

## 0.3.16 — 2026-09-04

- Frame the workspace as subtle, closely spaced panels and give split terminals the same visual separation while preserving draggable resizing and pane zoom.
- Refine the sessions sidebar with compact workspace cards, smaller agent marks, and lightweight space separators that keep groups distinct from sessions.
- Polish Files, Git, and Servers with a project-root summary, clearer staged changes, denser rows and cards, and more consistent panel metadata.

## 0.3.15 — 2026-09-03

- Let a single terminal use the empty titlebar area while preserving macOS window controls and keeping the tab strip available when multiple tabs are open.
- Refine sidebar spaces with compact headers, consistent chevrons, clearer nested-session connectors, and drag-and-drop support even when only one session exists.
- Keep newly created sessions inside the selected session's sidebar space.

## 0.3.14 — 2026-09-03

- Organize sessions into persistent, collapsible sidebar spaces that can be created from the empty sidebar, renamed, removed without deleting their sessions, and reordered with precise drag-and-drop insertion.
- Open the active workspace folder in an installed external IDE directly from Vibra.
- Persist window dimensions and let background refresh intervals be configured from Settings.
- Cache prepared Git diff documents so unchanged diffs avoid repeated parsing, highlighting, and layout work.

## 0.3.13 — 2026-09-02

- Render Git diffs more like an editor: JetBrains Mono at 12px, a dedicated gutter, a color bar for added/removed lines, full-brightness syntax, and tab expansion.
- Expand the theme picker with dual light/dark palettes for Nord, Gruvbox, Solarized, Dracula, Catppuccin, Tokyo Night, One, GitHub, Ayu, Everforest, Kanagawa, Rosé Pine, Monokai, and Warp, keeping the original Vibra families.
- Paint the terminal grid from the active theme (background, text, cursor, ANSI, and selection) instead of leaving the pane black while only chrome borders change.
- Tint syntax highlighting, modal overlays, and the terminal scrollbar from the same palette so light and dark styles stay consistent.
- Enrich the sessions sidebar with the highest-priority agent across every tab and split in a workspace, its live state, and its model when the CLI reports it explicitly.
- Keep the right utility tabs icon-only and let the file tree focus changed files in Git without replacing the terminal.

## 0.3.12 — 2026-08-24

- Retain agent detection, activity states, lifecycle hooks, and notifications while removing the agent/layout orchestration CLI; Vibra no longer creates panes/tabs, launches agents, or routes prompts between sessions.
- Show macOS notifications only when Vibra is in the background; when an agent finishes in a different foreground pane, play a short completion sound without a banner.

## 0.3.11 — 2026-08-23

- Clarify agent capabilities and require structured activity hooks for reliable prompt waits instead of timing out after heuristic-only submissions.
- Detect the current Cursor CLI through its preserved invocation name so Cursor sessions show their bundled icon even when the CLI runs on Node.js.
- Keep the Servers panel stable during unchanged background scans instead of repainting its populated list.

## 0.3.10 — 2026-08-21

- Drag terminal tabs and session-sidebar entries to reorder them, and drag split panes by their handle to swap places.
- Keep terminal-tab drags from moving the app window on macOS.
- Jump to tabs with ⌘1–⌘8, and to the last tab with ⌘9, matching Ghostty.
- Give every split pane a compact identity header with its alias, live command or directory, agent status, and focused-pane identity across tabs, Sessions, Servers, and context menus.

## 0.3.9 — 2026-08-21

- Add a Servers tab in the right sidebar that lists TCP listeners from workspace terminals and from processes whose working directory is inside an open project, with jump-to-pane, open URL, and stop.

## 0.3.8 — 2026-08-18

- Pause terminal, Git, and sidebar work when those surfaces are hidden so idle CPU stays low.
- Notify when an agent finishes even if the process exits or the session ends, and keep `cargo run` from crashing on notification setup.
- Save `workspace.json` as compact JSON, skip unchanged writes, and stop duplicating legacy Swift session data.
- Use less memory in the editor, file tree, and terminal grid on large files and long sessions.

## 0.3.7 — 2026-08-15

- Turn the right-sidebar Diff tab into a Git panel with three views: working tree, branch changes versus the default base, and a commit history with a lane graph.
- Keep a single user-resizable width for both sidebars instead of changing the Git panel width per view.

## 0.3.6 — 2026-08-14

- Open ⌘N (new session) and ⌘T (new tab) in the current terminal directory instead of the launch/project root.
- Restyle terminal tabs as compact pills: directory/command labels, close on every tab, split count, and agent status.
- Distinguish agent attention in the sidebar and tabs: permission requests use a red mark instead of a generic waiting dot.
- Restore macOS notifications when an agent finishes or needs attention in a hidden session or while Vibra is in the background.
- Show Claude and Codex hook status separately in Settings, with a toggle for agent notifications.
- Detect Goose sessions and show a Pi mark for the Pi coding agent.

## 0.3.5 — 2026-08-12

- Track terminal `cd` end-to-end: automatic session titles, titlebar, Files tree, and Diff root follow the live working directory.
- Keep cmux-style sidebar tabs in sync (directory name, branch with ahead/behind/dirty, and path).
- Add dual light/dark app themes (Midnight, Moss, Harbor, Cinder, Violet, Bloom) with Sistema/Claro/Oscuro mode in Settings.
- Persist theme preference and follow the system appearance when mode is Sistema.
- Bind agent aliases and waits to the live process/session so stale panes cannot receive prompts intended for a previous agent.
- Make launches transactional, preserve the user's selection with `--no-focus`, and report launch/wait timeouts as real errors.
- Read the live terminal tail independently of scroll position and sanitize automated prompt input.
- Process Claude and Codex lifecycle hooks in order, repair incomplete installations, and expose one intuitive activity-tracking control in Settings.

## 0.3.4 — 2026-08-11

- Sign release builds with Developer ID Application and notarize with Apple so Gatekeeper no longer blocks install.
- Make notarization the default path in `Scripts/release.sh` (opt out with `--no-notarize`).

## 0.3.3 — 2026-08-11

- Open Settings as a centered modal (⌘,) instead of embedding preferences in the sessions sidebar.
- Add right-click context menus on sessions and panes: rename, delete/close, split, and zoom.
- Route system paste (⌘V) like Warp: inject text with bracketed paste, and for CLI agents with an image on the clipboard send Ctrl+V so tools like Claude Code can attach screenshots.
- Show live working directory and git branch metadata (ahead/behind/dirty) on each sessions sidebar tab.
- Remove the left sidebar title bar; collapse sessions with the titlebar control or ⌘B.
- Restyle the Files tree with open/closed folder SVG icons, expand chevrons, indent guides, and clearer file-type glyphs.

## 0.3.2 — 2026-08-11

- Restore the macOS application menu (Vibra → Settings…, Check for Updates…, Quit) and basic File / Edit / View / Window menus.
- Open preferences from the menu or with `⌘,` (same settings panel as the command palette).
- Rebuild the Diff panel as Warp-style expandable file cards: accordion multi-expand, inline diffs, single line-number gutter, and an “Uncommitted changes” header.
- Add IDE-style syntax highlighting in the Diff panel (keywords, strings, comments, types, numbers) for Rust, JS/TS, Python, Swift, Go, shell, and common config formats.
- Resolve coding-agent identity from foreground TTY process, terminal title, then screen text so the Codex mark appears as soon as `codex` starts (not only after a screen banner).
- Add structured `SetAgentPresence` automation and idempotent Claude/Codex hook setup, so hooks report working, waiting-for-permission, idle, and session end states.
- Manage Claude/Codex hook integrations from Settings, with installed-state feedback and explicit install/update or uninstall actions.
- Let agents open and coordinate other agents via `$VIBRA_CLI`: `+agent open/start` (split/tab, `--cwd`, shell-ready wait), named targets, `+agent prompt/wait/read/list/rename/status`, `+pane split/tab --no-focus`, cross-pane `+pane run --pane`, `+agent kinds`, and `+skill`.

## 0.3.1 — 2026-08-11

- Restore coding-agent brand marks in the sessions sidebar with live idle/working/waiting status.
- Sanitize monochrome host environment variables (`NO_COLOR`, `FORCE_COLOR`, etc.) when spawning PTYs so agent colors match a dock-launched app.
- Paint terminal cell backgrounds as a full-bleed grid so full-screen agent TUIs no longer leave a cut-off strip at the pane edge.
- Keep the shell theme intact: surface fill follows the live TUI color instead of forcing pure black.

## 0.3.0 — 2026-08-09

- Make the GPUI runtime the official stable Vibra release, replacing SwiftUI/AppKit and `libghostty`.
- Re-embed Sparkle with the existing EdDSA feed so installed copies can update again from the stable appcast.
- Replace `libghostty` with `alacritty_terminal`, preserving long-lived PTYs, terminal search, selection, mouse protocols and modern keyboard modes.
- Add recursive terminal splits, persistent ratios, geometric focus, resizing and pane zoom.
- Combine Files and read-only Git diffs in one focused right sidebar.
- Add a built-in file explorer and UTF-8 editor with atomic saves and conflict detection.
- Simplify the chrome toward a Herdr-like layout: no focus ring on panes, sessions-only left sidebar, and a full-height terminal when a single tab is open.
- Restyle Files/Diff as subtle underline tabs; move file actions into a compact header with double-click to open.
- Rebuild the Diff panel as a Warp-style master/detail view with a compact change list and full remaining height for the selected file.
- Toggle sidebars with `⌘B` (sessions) and `⌥⌘B` (Files and Diff); check for updates with `⌘U`.
- Preserve the `Vibra.app` identity and import the Swift workspace with a one-time backup before conversion.
- Import settings and workspaces created by the standalone VibraGPUI preview when no canonical Vibra state exists.
- Port signing, universal builds, notarization and DMG packaging to Cargo.

## 0.3.0-beta.1 — 2026-08-09

- First public GPUI prerelease for migration validation.

## 0.2.7 — 2026-08-06

- Restore the terminal's normal rendering by removing the experimental command-block overlay.
- Replace the xAI mark with the current Grok icon in agent badges.

## 0.2.6 — 2026-08-06

- Fix the header `IDE` button (and ⇧⌘E) so it opens the active console directory instead of the project root (often `$HOME` for ungrouped tabs).
- Upgrade Git changes with filtering, file-type icons, syntax highlighting, word-level edits, and unified or split diff layouts.
- Group terminal history into subtle command blocks without interfering with selection, links, or scrolling.
- Redesign sidebar sessions with clearer hierarchy, metadata, agent marks, and live activity states.
- Add optional macOS notifications when an agent finishes in a hidden session or while Vibra is in the background.
- Detect Grok sessions and display the official Grok mark alongside the other supported coding agents.

## 0.2.5 — 2026-08-03

- Simplify the terminal sidebar into a compact, route-aware tab list with drag-and-drop ordering.
- Add drag-and-drop ordering for nested terminal tabs.
- Add a session context view to the right sidebar with Git state and the active process tree.
- Keep the Git branch and change summary visible across the right sidebar views.
- Add a compact `IDE ↗` launcher in the window header.

## 0.2.4 — 2026-07-31

- Open the current project or a selected file in an external IDE (Cursor, VS Code, Zed, Windsurf, Xcode, and others).
- Prefer a default editor in Settings → General; reach it from the session header, File menu (⇧⌘E), and context menus.
- Polish sidebar geometry and resizing.

## 0.2.3 — 2026-07-27

- Unify app chrome and terminal under one surface: Ghostty config by default (Match Ghostty), with Catalog and Vibra as options.
- Drive sidebars, headers, and accents from the same resolved Ghostty/catalog/Vibra colors as the terminal.
- Add an Appearance settings tab with font, cursor, background opacity, and 485 catalog themes.
- Apply appearance changes live to open terminal sessions.
- Fix duplicate menu bar items caused by registering commands on multiple window groups.

## 0.2.2 — 2026-07-27

- Redesign terminal workspace navigation with a resizable terminal sidebar.
- Organize vertical tabs into folders, with create, rename, remove, and drag-and-drop.
- Clarify tab shortcuts: ⌘N for a new tab, ⌘T for a nested terminal tab, ⇧⌘N for a new window, and ⌘O to open a directory.
- Show branch, path, and nested-tab count in the terminal sidebar.
- Restore the Vibra purple accent color.

## 0.2.1 — 2026-07-25

- Add cmux-style workspaces with independent terminal tabs inside each workspace.
- Show coding-agent activity in the sidebar, including ready, working, attention, and finished states.
- Add optional Codex lifecycle hooks with a transcript-based fallback for status detection.
- Add collapsible inline Git diffs while keeping the expanded in-app diff viewer.
- Align terminal typography and spacing more closely with the user's Ghostty configuration.
- Reduce background polling, transcript reads, and unnecessary SwiftUI updates.

## 0.2.0 — 2026-07-24

- Add in-app updates over Sparkle, checked daily and on demand.
- Publish signed universal disk images through GitHub Releases.
- Add a download page and update feed served from GitHub Pages.
- Add an event-driven Git changes sidebar.
- Render bounded unified diffs with native SwiftUI views.
- Add stage and unstage actions for individual files and the repository.
- Render terminal tabs from the state of the session they own.
- Reduce the visible brand treatment to a text-only application name.

## 0.1.0 — 2026-07-24

- Create the independent Vibra repository.
- Add the native macOS application shell.
- Integrate long-lived libghostty terminal sessions.
- Add projects, terminal tabs, workspace restoration, and lifecycle tests.
