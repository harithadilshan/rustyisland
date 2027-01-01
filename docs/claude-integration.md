# Claude Code in the island

This fork adds one thing to rustyisland: it shows Claude Code's sessions. Which ones are working, which one waits for
you, which one has finished.

Everything else is upstream's (<https://github.com/Cheyckit/rustyisland>), and the fork is built so that it can be put
onto each new upstream release again: the integration lives in files of its own, and upstream's files are changed only
where the new code has to be hooked in.

## Branches

- `main` mirrors upstream and never gets the fork's commits.
- `claude-integration` is `main` plus the fork's commits.

## What is built

| Part | State |
| --- | --- |
| Session model, state file format, ordering, ageing (`island-core`) | done |
| Folder watcher: the island reads the state files and logs what changes | done |
| Peek when a session starts to wait or finishes | done |
| The closed island keeps showing a waiting session | done |
| Session list in the Notifications tab; a click goes to the session's editor window | done |
| Hook for Claude Code in WSL, with its installer | done |
| Hook for Claude Code on Windows | not built, see "Claude Code on Windows" |
| Two switches in the island's Settings tab | done |

## What you see

**A peek** when a session starts to wait for you or finishes: the island opens its notification card for a few seconds,
with "*project* needs permission", "*project* has a question" or "*project* is done" and one line of detail (the
command, the question, the start of the answer). A click on the card goes to the session's editor window, as a click in
the list does.

These peeks follow the island's rules for notifications. Windows' Do Not Disturb, an app in full screen, a running focus
session and "Popups off" in the Notifications tab hold the peek back, and an island that is open at that moment does not
peek either. What was already waiting when the island started is not announced again.

**A line in the closed island** for as long as a session waits for you: "*project* needs permission" or "*project* has
a question", with "+2" behind it when two more wait. It names the session that has waited longest, and it stays until
that session is answered. Meanwhile it takes the place of what the closed island shows otherwise (the clock, the song,
a countdown); the peek, the volume display and the open island still come over it.

The line is what the peek cannot be: it does not go away after a few seconds. So it also comes up where the island is
hidden, over a maximized window and with "Always hide" on, and the island hides again once nothing waits. It stays away
over an app in full screen, as the island does. Do Not Disturb holds back the peek, not this line, which makes no sound
and does not move.

**The list** of all sessions, in the island's Notifications tab above the notifications. One row for each session: what
it is doing ("*project* needs permission", "has a question", "is done", "is working", "is idle"), the line of detail,
and for how long. The order is the one under "Order of the list" below; a session that waits has a coloured badge, an
old one is dimmed. While a session waits, the island opens on this tab.

- **A click on a row** brings the editor window of that project to the front and closes the island. The window is
  found by its title, see "The editor window" below. Where there is none, nothing happens.
- **The X of a row** takes the session off the list: it deletes the session's state file. That is for the session that
  died without saying so and would stay until it expires. A session that is alive comes back with its next change.
- **A dot** beside the time marks news you have not looked at: the session began to wait or finished, and you have
  neither clicked it nor its peek. "Clear all" takes the dots away together with the notifications.

A session's peek is not listed a second time among the notifications; its row says the same, for as long as it is true.

The list is a part of the Notifications tab and not a tab of its own: a new tab needs changes in about ten places of
four upstream files (the list of tabs and its tests, the tab's key in the settings, its height, its icon in two
places), and those are the places that change when upstream adds a tab. The price: with the Notifications tab hidden
in Settings, the list is hidden too.

## The switches

The island's Settings tab has two switches at the right end of the "Tabs" row, both on at first:

- **Claude.** Off, the island shows nothing of Claude Code: no peek, no line in the closed island, no list. The state
  files are still read and the expired ones deleted, so the list is there again the moment it is switched back on.
- **Popups.** Off, a session that starts to wait or finishes opens no peek and makes no sound. The line in the closed
  island and the list stay, and the session's row still gets its dot. With "Claude" off this switch has nothing to act
  on and is shown dimmed. It is about the sessions only: the "Popups" switch in the Notifications tab is upstream's
  and holds back the peek of every notification, a session's too.

They stand in that row, and not in one of their own, because the Settings page has no line to spare: it fills the open
island, which is as tall as upstream lets it get, and one more row would make the page scroll.

They are kept in `claude.toml` in the island's data folder, beside the island's `settings.toml`:

```toml
sessions = true
popups = true
```

`sessions` is the "Claude" switch. A switch the file leaves out is on, and so are both when the file is missing or
cannot be read. The file is read when the island starts; a change made by hand counts from the next start. It is a file
of its own because `settings.toml` is upstream's: the store's build writes that file anew from the settings it knows
and would drop the fork's two with every change, and reading them there would mean new fields in upstream's `Settings`.

**The words.** What the island says about the sessions goes through the island's catalog like upstream's own text: the
English text in the source is the key, and a language's catalog gives the translation. The five catalogs in
`crates/island-core/i18n` are upstream's files, and the fork adds no entries to them, so these show in English in every
language:

```text
"{name} needs permission"   "{name} has a question"   "{name} is done"
"{name} is working"         "{name} is idle"
```

"Popups" on the switch is upstream's own key and is translated; "Claude" is a name. To translate the five, put them
into `i18n\<language>.toml` beside the program (`i18n\fr.toml`, say), which the island lays over its own catalog at
the start:

```toml
"{name} needs permission" = "{name} demande une autorisation"
```

## The fork's own files

| File | What it is |
| --- | --- |
| `crates/island-core/src/claude.rs` | The rules, without Windows in them: a session, reading its state file, the order of the list, what fades and what expires, what the user is told, which window title is a session's editor, the two switches and how their file reads. Unit-tested. |
| `crates/rustyisland/src/win/claude.rs` | The watcher: a thread that reads the folder when Windows reports a change in it, deletes what has expired, and sends the sessions to the views. What a click does: delete a session's file, bring its editor window to the front. And the two switches as they are now, with their file. |
| `crates/rustyisland/src/app/claude.rs` | The view's share: what the island shows of the sessions, and the two switches in the Settings tab. A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it. |
| `claude-hooks/state.sh` | The hook that Claude Code runs in WSL: it writes the state files. |
| `claude-hooks/install.sh` | Puts the hook into Claude Code's settings, and takes it out again. |
| `claude-hooks/test.sh` | Checks the two in a temporary folder. |
| `claude-hooks/.gitattributes` | Keeps the three scripts with Unix line ends in a checkout on Windows, where WSL runs them from. |
| `docs/claude-integration.md` | This file. |

## Upstream files the fork touches

Each place carries a comment with the word `claude-integration`, so `git grep claude-integration` lists them all. These
are the only places where moving to a new upstream release can conflict.

| File | Change | Why |
| --- | --- | --- |
| `crates/island-core/src/lib.rs` | one `pub mod claude;` line | makes the new module part of the crate |
| `crates/rustyisland/src/win/mod.rs` | one `pub mod claude;` line | makes the watcher part of the crate |
| `crates/rustyisland/src/win/mod.rs` | the `Claude` variant of `Event` | what the watcher sends to the views |
| `crates/rustyisland/src/win/mod.rs` | one arm in `kept` | a view opened later (a monitor plugged in) gets the sessions too |
| `crates/rustyisland/src/app.rs` | one `win::claude::spawn` call in `run` | starts the watcher beside upstream's |
| `crates/rustyisland/src/app.rs` | one arm in `drain` | hands the watcher's news to the view (the `match` over `Event` has no catch-all arm, so the new variant needs one) |
| `crates/rustyisland/src/app.rs` | one `mod claude;` line | makes `app/claude.rs` part of the crate |
| `crates/rustyisland/src/app.rs` | an early return at the top of `open_notif` | a click on a session's notification must not go to upstream's "start the app that sent it" |
| `crates/rustyisland/src/app.rs` | an early `return true` at the top of `mini_active` | a waiting session keeps the closed island in its wider shape, and on screen where it is hidden |
| `crates/rustyisland/src/app.rs` | one `else if` arm in `render`, before the arm that draws the closed island's contents | draws the waiting session there in the place of upstream's contents |
| `crates/rustyisland/src/app.rs` | one call in `notifications_body`, before the loop over the notifications | puts the session rows at the top of the tab's list |
| `crates/rustyisland/src/app.rs` | a `continue` at the top of that loop | a session's notification is not listed a second time under its row |
| `crates/rustyisland/src/app.rs` | an early return at the top of `rows_in_tab` | the height of the open island counts the session rows |
| `crates/rustyisland/src/app.rs` | one line in `settings_body`, after the loop that fills the row of tabs | puts the two switches at the end of that row |

## The state files

Claude Code does not talk to the island. A hook of Claude Code writes a small file whenever a session changes its state,
and the island reads the folder. Nothing listens on a port and nothing runs between the two.

**Folder.** `claude` in the island's data folder: `%APPDATA%\rustyisland\claude`, or `<data>\rustyisland\claude` when
rustyfiles is a portable copy. The island creates it. A hook writes only while the folder exists, so on a PC without
this build a hook does nothing.

**Files.** One per session, named `<session id>.json`. A writer puts the text into a file with another ending in the
same folder (`<anything>.tmp`) and renames that onto the `.json`, so the island never reads half a file. Other files in
the folder are ignored.

**Content.** One JSON object, UTF-8:

```json
{
  "v": 1,
  "session_id": "0b1c6a4e-7d0f-4c57-9d53-6f2f1c1f3a10",
  "state": "waiting_permission",
  "project": "rustyisland",
  "cwd": "/home/me/src/rustyisland",
  "detail": "Bash: cargo build --release",
  "source": "wsl:Ubuntu"
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `v` | yes | Version of this format, now `1`. A file with another number is skipped, not guessed at. |
| `session_id` | yes | Claude Code's id of the session. |
| `state` | yes | `working`, `waiting_permission`, `waiting_question`, `done` or `idle`. |
| `project` | no | The project folder's name, which is what the island calls the session. Left out, the last folder of `cwd` is used. |
| `cwd` | no | The session's working directory, as the session sees it. |
| `detail` | no | One line about the state: the prompt it works on, the command that waits for permission, the question, the start of the answer. |
| `source` | no | Where the session runs: `wsl:<distro>`, `linux` or `windows`. |

Fields the island does not know are ignored, so a hook may add some without a new version. Text is cut to one line
(`detail` to 240 characters).

**Time.** The file has no time in it. The time of a state is the file's modification time, which Windows stamps with its
own clock whoever writes the file; a WSL clock that has drifted cannot make a session look old or new.

**States.**

| State | Means |
| --- | --- |
| `working` | Claude is working on a prompt. |
| `waiting_permission` | A tool call waits for you to allow or deny it. |
| `waiting_question` | Claude asked you a question. |
| `done` | The answer is there; the session waits for the next prompt. |
| `idle` | Open, with nothing asked of it yet. |

When a session ends, its hook deletes the file.

## The hook

`claude-hooks/state.sh` writes these files for Claude Code in WSL (and on Linux). Claude Code runs it at the events in
the table below and hands it the event as JSON; the hook works out the session's state and writes the file. It prints
nothing and always exits 0, so it cannot block or fail a session, and where the island's folder does not exist it writes
nothing.

**Installing.** Inside WSL, from a checkout of this fork:

```sh
claude-hooks/install.sh            # install, or update an earlier install
claude-hooks/install.sh --remove   # take it out again
```

The installer copies the hook to `~/.claude/hooks/rustyisland-state.sh` and adds one entry for each of twelve events to
`~/.claude/settings.json` (or to the one in `$CLAUDE_CONFIG_DIR`). Other hooks and settings stay as they are and keep
their order; only the layout of the file changes, because `jq` writes it anew. The file as it was is kept beside it as
`settings.json.before-rustyisland`. Installing a second time changes nothing. `--remove` takes out the entries that run
this hook and no others, and deletes the hook and what it keeps in memory.

The island's folder is found by asking Windows for `%APPDATA%`. For a portable rustyfiles, name it, as a Windows path or
a WSL path:

```sh
claude-hooks/install.sh --dir 'D:\rustyfiles\data\rustyisland\claude'
```

Both need `jq`, and the hook uses `flock`, which a WSL distro has. Claude Code takes its hooks when a session starts:
a session that is open may be without the hook, or still have it, until it is started again.

`claude-hooks/test.sh` checks the hook and the installer: made-up events and settings files of several kinds, all in a
temporary folder.

**Which event sets which state.**

| Event | State | Detail |
| --- | --- | --- |
| `SessionStart`, except the one after compacting | `idle` | |
| `UserPromptSubmit` | `working` | the first line of the prompt |
| `PermissionRequest`, for every tool but `AskUserQuestion` | `waiting_permission` | the tool and its command, file or address |
| `PreToolUse` of `AskUserQuestion` | `waiting_question` | the question |
| the Bash command that waited starts (see below) | `working` | the prompt again |
| `PostToolUse`, `PostToolUseFailure` or `PermissionDenied` of the call that waited, `PostToolBatch` of its batch | `working` | the prompt again |
| `Stop` | `done` | the first line of the answer |
| `StopFailure` | `done` | the error |
| `Interrupt` | `idle` | |
| `SessionEnd` | the file is deleted | |

"The first line" is the first line that has text and is not a markdown heading, without its markup. A tool call that
finishes while another one waits (a second call of the same batch, a subagent's) changes nothing.

**When you allow a call.** Claude Code has no event for the moment you answer a permission prompt. If you refuse, an
event follows at once: `PostToolBatch` when Claude goes on, `Interrupt` when it stops. If you allow, the next event is
the end of the tool call, and a command can run for minutes while the island still says that it waits for you.

For Bash the hook closes that gap itself. At `SessionStart` it adds one line to the session's env file
(`CLAUDE_ENV_FILE`), whose lines Claude Code puts in front of every Bash command of the session. The line calls the hook
with what the shell was started with, and when that is the command that waits, the session is `working` again. Other
tools stay `waiting_permission` until they have finished. For most that is at once; a slow MCP tool is the exception.

The hook recognises the command by the way Claude Code 2.1 starts one, `... eval '<command>' < /dev/null && pwd -P >|
<file>`, which is not documented. Should a later version start commands differently, nothing breaks: a session then
waits until its command has finished, as it does for other tools. To check after an update of Claude Code, let a session
run `sleep 20 && touch island-check.txt`, allow it, and see the island's line go away at once and not 20 seconds later.
`sleep 20` alone is no test, and neither is a session in auto mode: Claude Code runs both without asking.

**What it costs.** Claude Code measured 7 ms for the hook at a tool call that changes nothing, which is what most calls
are (WSL 2, where starting a process is slow). The line in the env file adds 1.5 ms to a Bash command. When the state
changes, the hook returns after about 11 ms and writes to the Windows drive after that.

**What it keeps.** One small file in memory for each session, in `$XDG_RUNTIME_DIR/rustyisland-claude` (or `/dev/shm`):
the last state, so that the many events that change nothing end early, and the call that waits. It goes when the session
ends.

**Limits.**

- One waiting call is remembered for each session. When two prompts are open at once (two subagents), the island names
  the later one and stops saying "waits" when that one is answered.
- A session in auto mode asks less: Claude Code decides most tool calls itself, and for those no `PermissionRequest`
  comes. The island then shows the session as working until it is done. Seen with the check command above in the
  Visual Studio Code extension.
- A session that is killed says nothing. Its file stays until it expires (see "Ageing") or you take it off the list.
- A session without a window (`claude -p` in a script) is a session too: it is listed while it runs, and its "done"
  goes when its process ends.

**Checked with** Claude Code 2.1.358 in WSL 2, in sessions without a terminal that a program drove over the
`stream-json` protocol and whose permission requests it answered: allowed, refused, asked a question, interrupted.
Also in one session of the Visual Studio Code extension: its start, a prompt, a question that was asked and answered,
and the end of each answer came to the island as `idle`, `working`, `waiting_question` and `done`. Not checked: a
permission prompt answered by a person, in the terminal or in Visual Studio Code. `StopFailure`, `PermissionDenied` and
`PostToolUseFailure` are in the table by Claude Code's documentation; they did not come up.

## Claude Code on Windows

Not built. The hook runs at every tool call, so it has to start fast, and on Windows a script does not: starting
PowerShell takes 0.7 seconds on the PC this was written on, Git Bash's `sh` 0.15 seconds and each program it calls
another 0.06, and neither `jq` nor `flock` is there. What fits is a small program of its own, built from this workspace,
that follows the rules of `state.sh` and writes `"source": "windows"`, with an installer for
`%USERPROFILE%\.claude\settings.json`. Until it exists, sessions of Claude Code on Windows are not shown.

## Order of the list

The sessions that wait for you come first, the one that has waited longest on top. Then the finished ones, the working
ones and the idle ones, each group with the latest on top. Sessions that have faded come last.

## The editor window

A click on a session looks for the window to bring to the front among the windows on the desktop, by title, from the
one used last to the one used longest ago:

- A session from WSL (`source` is `wsl:Ubuntu`) belongs to the window whose title has "*project* [WSL: Ubuntu]" as a
  part between its " - ". That is how Visual Studio Code, and the editors built on it, name a folder opened in WSL:
  "main.rs - api-server [WSL: Ubuntu] - Visual Studio Code".
- Any other session belongs to a window of Visual Studio Code whose title has the project as such a part:
  "main.rs - api-server - Visual Studio Code".

Upper and lower case do not matter. No window is found for a session in a plain terminal, for a workspace of several
folders (its window is named after the workspace), and where `window.title` has been set to something else.

## Ageing

A session that dies (a closed terminal, a crash, a shutdown) deletes nothing, and no process runs beside the sessions to
notice. So the island goes by the time of the file:

- **Faded after 1 hour** without a write, unless the session waits for you: it is shown dimmed, below the others. A
  waiting session never fades; it is as blocked after three hours as after three minutes.
- **Deleted after 24 hours** without a write.
- **Deleted when it is from before you signed in to Windows.** Signing out ends every session, WSL's included. (The time
  since the boot would not do: a shutdown with fast startup keeps it running.)

The island deletes the expired files itself, and temporary files that a killed hook left behind. It reads the folder
when Windows reports a change in it, and every 30 seconds besides, because a session fades and expires with nothing
written.

## Trying it by hand

With the island running, write a state file the way a hook does (PowerShell):

```powershell
$dir = "$env:APPDATA\rustyisland\claude"
'{"v":1,"session_id":"test-1","state":"waiting_permission","project":"demo","detail":"Bash: cargo test"}' |
    Set-Content "$dir\test-1.tmp" -NoNewline
Move-Item "$dir\test-1.tmp" "$dir\test-1.json" -Force
```

The island's log (`log.txt` in its data folder) gets a line for every session that comes, changes its state or goes,
with the project and the start of the id, never with what the session asks or answers:

```text
claude: watching C:\Users\me\AppData\Roaming\rustyisland\claude (signed in at 1798697370)
claude: demo (test-1) WaitingPermission
claude: demo (test-1) gone
```

A file that is not read is named there once, with the reason (`claude: bad.json skipped: ...`). Delete the file to end
the test session.

## The store and a build of this fork

What rustyfiles' add-on store does with an installed rustyisland, and what the island does itself. The store's side
was read in rustyfiles' source (`crates/rf-app/src/addons.rs` and `addons_page.rs`, version 1.3.4). The island's side
is upstream's `win/update.rs`, `win/startup.rs` and `win/instance.rs`, which the fork leaves as they are; the handing
over and the script were also tried, with two copies of one build in a test folder.

**Where the store keeps it.** `%LOCALAPPDATA%\rustyfiles-addons\rustyisland\<version>\rustyisland.exe`, with
`installed.json` beside the version folders, which names the version and the program. The store never looks into the
program: whatever file stands there is "rustyisland *version*, installed".

**An update.** rustyfiles reads the list of add-ons 30 seconds after it starts and every 6 hours after that. When the
list has a newer version than `installed.json` names, rustyfiles installs it by itself if "update add-ons automatically"
is on. Otherwise it waits for a click: on Update in the add-on's card, or on the notice in the status bar, which
installs every waiting update at once. Installing unpacks the new version into a folder of its own, writes
`installed.json`, and deletes the other version folders as far as Windows lets it while a program in them runs.

The island reads `installed.json` every 15 seconds. When that names another version than the folder the island runs
from, and that version's program is there, the island starts it and quits.

**Remove.** The card's Remove ends every program that runs from the add-on's folder and deletes the folder.

**What stays.** The island's data is not in that folder. `%APPDATA%\rustyisland`, with the settings, `claude.toml` and
the state files, is touched by neither an update nor Remove.

**Starting at sign-in.** The store does not start the island; only the Open button of its card does. "Start with
Windows" in the island's Settings writes a Run entry that runs a script in the data folder. The script looks for
`installed.json` two folders above the program that wrote it and starts the program named there; where there is no
such file, or the program it names is gone, it starts the program that wrote it. An island with the switch on writes
the script anew each time it starts.

**One island.** A second rustyisland that is started tells the running one to open its Settings, and ends.

So it matters where a build of this fork is put:

| | In the store's folder, in the place of the store's program | In a folder of its own |
| --- | --- | --- |
| A store update | replaces it. The new version is upstream's; the running fork hands over to it within 15 seconds, and from then on no session is shown. Nothing says so. | does not reach it |
| The card's Remove | ends and deletes it | does not reach it |
| The card in rustyfiles | "installed", and Open starts the fork's build | "not installed" |
| Start at sign-in | "Start with Windows" | "Start with Windows" |
| A new upstream release | is offered as an update in rustyfiles | is not announced |

Beside a build in a folder of its own, the store's rustyisland should not be installed as well: the island that starts
first is the one that runs, and each one with "Start with Windows" on makes the sign-in script start itself.

### A build in a folder of its own

Any folder will do that the store does not manage and that has no `installed.json` in the folder above it, which the
island and its sign-in script would follow. These steps use `%LOCALAPPDATA%\rustyisland-claude\current`. If the store's
rustyisland is installed, take it out first with Remove on its card.

```powershell
cargo build --release -p rustyisland
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\rustyisland-claude\current"
Copy-Item target\release\rustyisland.exe "$env:LOCALAPPDATA\rustyisland-claude\current\"
explorer "$env:LOCALAPPDATA\rustyisland-claude\current\rustyisland.exe"
```

The last line starts the island through Explorer, as a double click does, so that it does not belong to the window the
line was typed in. With "Start with Windows" on in its Settings, an island that starts from the new folder writes the
sign-in script anew, and from then on Windows starts this build. Nothing else is installed: the Start menu has no entry
for it, and rustyfiles' card cannot open it. To start it by hand, run the program, for example with Win+R and its path.

A running island keeps its program file open. To put a newer build in its place, close the island first:

```powershell
& "$env:LOCALAPPDATA\rustyisland-claude\current\rustyisland.exe" --quit
Wait-Process rustyisland -ErrorAction SilentlyContinue
Copy-Item target\release\rustyisland.exe "$env:LOCALAPPDATA\rustyisland-claude\current\" -Force
explorer "$env:LOCALAPPDATA\rustyisland-claude\current\rustyisland.exe"
```

To go back to upstream's build, close the island, delete the folder, install rustyisland from the store and open it from
its card: it writes the sign-in script anew as well.

Checked on Windows 11 with this folder: the first start rewrote the sign-in script to name it, the Run entry's command
started the island from it, and the lines for a newer build ran as written. Signing out and in again was not part of
the check, and neither was going back to upstream's build.

## Moving to a new upstream release

```powershell
git fetch upstream --tags
git switch main
git merge --ff-only upstream/main
git switch claude-integration
git rebase main
```

A conflict can only come up in the commits that touch upstream's files (the table above). Those commits are small and
hold nothing but the hook-in lines: take upstream's side of the file, put the marked lines back in, and continue the
rebase. Then check the result the way upstream's CI does:

```powershell
cargo test --workspace
cargo build --release -p rustyisland
```

Then put the new build in the place of the one that runs, with the lines for a newer build under "A build in a folder
of its own".
