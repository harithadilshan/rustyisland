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
| Session list | not yet |
| Hooks for Claude Code in WSL and on Windows, with their installer | not yet |
| Switches in Settings | not yet |

## What you see

**A peek** when a session starts to wait for you or finishes: the island opens its notification card for a few seconds,
with "*project* needs permission", "*project* has a question" or "*project* is done" and one line of detail (the
command, the question, the start of the answer). It is an entry in the island's Notifications tab like any other, with
two differences: each session has at most one, and it leaves by itself once the session moves on (you answered, it
works again, it ended).

These peeks follow the island's rules for notifications. Windows' Do Not Disturb, an app in full screen, a running focus
session and "Popups off" hold the peek back, and an island that is open at that moment does not peek either; the entry
is still listed. What was already waiting when the island started is not announced again.

**A line in the closed island** for as long as a session waits for you: "*project* needs permission" or "*project* has
a question", with "+2" behind it when two more wait. It names the session that has waited longest, and it stays until
that session is answered. Meanwhile it takes the place of what the closed island shows otherwise (the clock, the song,
a countdown); the peek, the volume display and the open island still come over it.

The line is what the peek cannot be: it does not go away after a few seconds. So it also comes up where the island is
hidden, over a maximized window and with "Always hide" on, and the island hides again once nothing waits. It stays away
over an app in full screen, as the island does. Do Not Disturb holds back the peek, not this line, which makes no sound
and does not move.

## The fork's own files

| File | What it is |
| --- | --- |
| `crates/island-core/src/claude.rs` | The rules, without Windows in them: a session, reading its state file, the order of the list, what fades and what expires, what the user is told. Unit-tested. |
| `crates/rustyisland/src/win/claude.rs` | The watcher: a thread that reads the folder when Windows reports a change in it, deletes what has expired, and sends the sessions to the views. |
| `crates/rustyisland/src/app/claude.rs` | The view's share: what the island shows of the sessions. A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it. |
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
| `detail` | no | One line about the state: the command that waits for permission, the question, the start of the answer. |
| `source` | no | Where the session runs: `wsl:<distro>` or `windows`. |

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

## Order of the list

The sessions that wait for you come first, the one that has waited longest on top. Then the finished ones, the working
ones and the idle ones, each group with the latest on top. Sessions that have faded come last.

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
