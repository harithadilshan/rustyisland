# Claude Code in the island

This fork adds one thing to rustyisland: it shows Claude Code's sessions. Which ones are working, which one waits for
you, which one has finished.

Everything else is upstream's (<https://github.com/Cheyckit/rustyisland>), and the fork is built so that it can be put
onto each new upstream release again: the integration lives in files of its own, and upstream's files are changed only
where the new code has to be hooked in.

## Branches and tags

Two branches, and a tag for each upstream release the fork has stood on:

- `main` mirrors upstream and never gets the fork's commits.
- `claude-integration` is `main` plus the fork's commits: the fork on the latest upstream release. All work happens
  here.
- `claude-v<version>` is a tag: the fork as it was on that upstream release (`claude-v1.0.5`). It is made when a newer
  release comes, just before `claude-integration` is put onto it. `git tag -l "claude-v*"` lists them.

What keeps this free of trouble:

- The fork's tags start with `claude-v`, never with `v` alone. `v1.0.5` is upstream's name for upstream's own commit,
  and a pushed tag that starts with `v` sets off upstream's release workflow (`.github/workflows/release.yml`).
- A pushed tag is not moved. A fix to a version that has its tag gets a tag of its own with one more number
  (`claude-v1.0.6.1`).
- Tags are pushed one by one, by name. `git push --tags` would send upstream's `v` tags along.
- No branch is kept for an old version. To change one, start a branch from its tag
  (`git switch -c fix-1.0.5 claude-v1.0.5`), tag the result, and delete the branch again.
- GitHub's "Sync fork" button is for `main` only. On `claude-integration` it would merge upstream in, or discard the
  fork's commits.
- After a rebase git refuses a plain push of `claude-integration` and suggests `git pull`. Do not pull: it would bring
  the old commits back in beside the new ones. This is the one place for `git push --force-with-lease`.

## What is built

| Part | State |
| --- | --- |
| Session model, state file format, ordering, ageing (`island-core`) | done |
| Folder watcher: the island reads the state files and logs what changes | done |
| A card of its own when a session starts to wait or finishes | done |
| The closed island shows a waiting session, and a session at work | done |
| The Claude tab: a card for each session; a click goes to the session's window | done |
| Hook for Claude Code in WSL, with its installer | done |
| Hook for Claude Code on Windows: the island's own program, with its installer | done, see "Claude Code on Windows" |
| Two switches in the island's Settings tab | done |
| More about each session in its file: title, program, model, mode, the tool at work, the time, the context | done: both hooks write it, the tab shows it |
| Allow and Deny in the island | done: in the tab's cards and on the card that peeks |
| How much of the plan is used | taken out again, see "What was tried and taken out" |
| Connecting Claude Code from the empty tab: on Windows, and in WSL's default distribution | done |
| Your own pictures inside the rings, still or animated | done |
| The Claude desktop app's own notifications on the fork's card | drawn, and looked at with a made-up one; not yet seen with a real one |

## What you see

**A card** when a session starts to wait for you or finishes. The island peeks for a few seconds, as it does for a
notification, and shows a card of the fork's own:

- **Its head**: Claude's mark in Claude's own colour, in a ring that says what the news is (amber and breathing: the
  session waits; green: it has finished). Beside it a title, "Claude wants to run a command", "Claude wants to change a
  file", "Claude wants to use *tool*", "Claude has a question" or "Claude has finished", and below the title the
  session's name, its project, "WSL" where it runs there, and for a finished one how long the answer took. At the right
  the icon of the program the session runs in.
- **A permission request**: what is asked, as it was written, and Allow and Deny under the rule of the tab's cards (see
  "Allow and Deny" below). Where the island may not answer, as for a session in a terminal, the card has the command
  and "Answer it in the session's own window".
- **A question**: the question in up to two lines, and the choices it offers.
- **A finished session**: the start of its answer in up to two lines.

A click on the card goes to the session's window, as a click in the list does. A pointer that rests on the card opens
the island, as it does on any peek, and the island then shows the Claude tab. The card is as tall as what it says.

These peeks follow the island's rules for notifications. Windows' Do Not Disturb, an app in full screen, a running focus
session and "Popups off" in the Notifications tab hold the peek back, and an island that is open at that moment does not
peek either. What was already waiting when the island started is not announced again.

**A line in the closed island** for as long as a session waits for you: Claude's mark in a small amber ring that
breathes, then "*name* needs permission" or "*name* has a question", with "+2" behind it when two more wait. It names
the session that has waited longest, and it stays until that session is answered. Meanwhile it takes the place of what
the closed island shows otherwise (the clock, the song, a countdown); the peek, the volume display and the open island
still come over it.

The line is what the peek cannot be: it does not go away after a few seconds. So it also comes up where the island is
hidden, over a maximized window and with "Always hide" on, and the island hides again once nothing waits. It stays away
over an app in full screen, as the island does. Do Not Disturb holds back the peek, not this line, which makes no sound.

**A session at work** shows in the closed island too, where nothing waits: the mark in a ring whose arc goes round, the
session's name and for how long it has been at its prompt; "3 working" where that many are at work. Unlike the line of
a waiting session it gives way to everything: to a song, a countdown and an appointment, which upstream shows there,
and to "Idle: Always" in the island's settings, which keeps the closed island as it is. It brings up nothing that is
hidden.

**The Claude tab**, the last in the tab bar before the gear. Its icon is Claude's mark, in the plain colours of the
other tabs' icons.
The tab has one line that sums the sessions up ("1 waiting", "2 working", "5 open"), with the "Popups" switch at its
right end (see "The switches" below), and a card for each session, in the order under "Order of the list" below:

- **A ring** around the icon of the program the session runs in: Visual Studio Code, a terminal, the Claude app. An arc
  goes round while the session works; the ring is amber and breathes while it waits for you; it is green once the
  session has finished. With "Reduce motion" the rings stand still.
- **What it is called**: Claude Code's own title for the session with the project beside it, or the project alone
  while it has no title; "WSL" where it runs there.
- **What it does**: the tool at work ("Editing export.ts", "Running cargo test") or, between two tools, the prompt;
  the command or the question it waits with, in amber; the start of its answer.
- **At the right**: for how long it has been at the prompt, counting, or how long ago it finished; below that the model
  and how full its context is.
- **A click on a card** brings the session's window to the front and closes the island, see "The session's window"
  below. Where there is none, nothing happens.
- **The X** of a finished or idle card takes the session off the list: it deletes the session's state file. That is
  for the session that died without saying so and would stay until it expires. A session that is alive comes back
  with its next change.
- **A dot** beside the time marks news you have not looked at: the session began to wait or finished, and you have
  neither clicked it nor its peek.

**Allow and Deny.** Where a session waits for permission and its hook waits for the island's answer (see "Answers"
under "The state files"), the card shows what is asked as it was written, and two buttons. Your answer goes to Claude
Code at once, and the session's own window takes its prompt away. A command that does not fit the card, which holds
three lines of sixty characters, cannot be allowed from it: the card then has only "Deny" and says to open the
session's window, where all of it can be read. Nothing is allowed unread. The same holds for a request that names
nothing, as that of a tool the hook has no words for. The card that peeks has the same buttons under the same rule.

**An empty tab** says that no session is open, and has a line for each place Claude Code runs in: "Claude Code on
Windows", and "Claude Code in WSL" where this PC has WSL. A line says "Connected" where the hook is in place, and has
a "Connect" button where it is not. The button does what the commands under "The hook" and "Claude Code on Windows" do,
and the line then says how it went, with the installer's own last words where it did not get through. For Windows,
"Connected" means that Claude Code's settings name this very program. For WSL the island cannot look without starting
WSL, so it goes by a note of its own: once it has seen a session that runs in WSL, or has installed the hook there
itself, it keeps an empty file `wsl-seen` in the folder of the session files, and the line says "Connected" from then
on. Where there is no such note the line offers "Connect", and pressing it again does no harm. The note does not
notice a hook that was later taken out inside WSL: delete the file to have the line ask again.

The lines are there whenever the tab is empty. With sessions listed, closing the finished and idle ones with their X
brings them back.

**A notification of the Claude desktop app itself** (a chat that has answered, say) peeks as a card of the same kind:
its title, its text, the app's icon. A click goes to the app, as for any notification, and the notification is listed
in the Notifications tab like any other. Where the app notifies of a session that its hook has just reported as
finished, that session's card stands in the notification's place, because it says more.

While a session waits, the island opens on this tab. A session's peek is not listed among the notifications; its card
says the same, for as long as it is true.

The tab is not one of upstream's own (`Settings::ALL_MAIN_TABS`): the app adds it to the island's tabs itself, while
the fork's "Claude" switch is on. So upstream's list of tabs, its settings file and its tests stay as they are, and a
build without the fork never finds a tab it does not know in its settings.

**What has been looked at, and what has not.** Every kind of card above, the two lines of the closed island and the
tab's icon were looked at in a test copy of the island, with made-up session files; an Allow clicked on the card that
peeks wrote its answer file. Not yet seen: the card of a real request answered from the island. And with no way to
try them short of moving the pointer or another program's window: the island opening on the Claude tab from a card the
pointer rests on, and a terminal's or the desktop app's window coming to the front after a click. Both "Connect"
buttons were pressed in a test copy whose Claude Code folder was a made-up one, on Windows and inside WSL: the entries
and the hook came to be there, and the real settings stayed as they were. Test pictures in the art folder, one of them
animated, showed inside the rings and moved. The card for the
desktop app's notification was looked at in a build that took a made-up notification for one of the app's; no real
one has come by yet.

## The switches

The fork has two switches, both on at first:

- **The Claude tab's switch**, in the island's Settings tab: the last of the icons in the "Tabs" row, with Claude's
  mark, beside the switches of the island's own tabs. Off, the island shows nothing of Claude Code: no tab, no peek,
  no line in the closed island. The state files are still read and the expired ones deleted, so the tab is there again
  the moment it is switched back on.
- **Popups**, at the right of the Claude tab's own header, in the look of the Notifications tab's switch of that name.
  Off ("Popups off"), a session that starts to wait or finishes opens no peek and makes no sound. The line in the
  closed island and the tab stay, and the session's card still gets its dot. It is about the sessions only: the
  "Popups" switch in the Notifications tab is upstream's and holds back the peek of every notification, a session's
  too.

Up to upstream 1.0.5 both stood as words at the right end of the "Tabs" row. Upstream 1.0.6 put its own Sound switch
there, and the row has room for one more icon and no more; the Settings page has no line to spare for a row of the
fork's own, because it fills the open island, which is as tall as upstream lets it get.

They are kept in `claude.toml` in the island's data folder, beside the island's `settings.toml`:

```toml
sessions = true
popups = true
answers = true
```

`sessions` is the Claude tab's switch and `popups` the one in the tab's header. `answers` has no switch yet: it says whether the island takes
the answers to permission requests (see "Answers" under "The state files"). A switch the file leaves out is on, and so
are all of them when the file is missing or cannot be read. The file is read when the island starts; a change made by
hand counts from the next start. It is a file of its own because `settings.toml` is upstream's: the store's build
writes that file anew from the settings it knows and would drop the fork's with every change, and reading them there
would mean new fields in upstream's `Settings`.

**The words.** What the island says about the sessions goes through the island's catalog like upstream's own text: the
English text in the source is the key, and a language's catalog gives the translation. The five catalogs in
`crates/island-core/i18n` are upstream's files, and the fork adds no entries to them, so these show in English in every
language:

```text
"{name} needs permission"   "{name} has a question"   "{name} is done"
"{name} is working"         "{name} is idle"
"{n} waiting"   "{n} working"   "{n} open"   "Thinking"   "Searching"   "Browsing the web"   "Nothing asked yet"
"Running {name}"   "Editing {name}"   "Reading {name}"   "Using {name}"
"Wants to run a command"   "Wants to use {name}"   "Allow"   "Deny"   "Allowed"   "Denied"
"Open it to read all of the command"   "Open it to see what it asks"
"Claude wants to run a command"   "Claude wants to change a file"   "Claude wants to use {name}"
"Claude needs your permission"   "Claude has a question"   "Claude has finished"
"Answer it in the session's own window"
"No Claude Code session is open"   "Sessions show up here once Claude Code is connected:"
"Claude Code on Windows"   "Claude Code in WSL"   "Connect"   "Connected"   "Connecting…"   "Try again"
```

"Popups" on the switch is upstream's own key and is translated; "Claude" is a name. To translate the others, put them
into `i18n\<language>.toml` beside the program (`i18n\fr.toml`, say), which the island lays over its own catalog at
the start:

```toml
"{name} needs permission" = "{name} demande une autorisation"
```

## The fork's own files

| File | What it is |
| --- | --- |
| `crates/island-core/src/claude.rs` | The rules, without Windows in them: a session, reading its state file, the order of the list, what fades and what expires, what the user is told, which window title is a session's editor, the switches and how their file reads. Unit-tested. |
| `crates/island-core/src/claude/hook.rs` | The hook's rules for Windows: what each of Claude Code's events makes of a session's file, and the answer to a permission request. Unit-tested. |
| `crates/island-core/src/claude/setup.rs` | Puts the hook into the text of Claude Code's settings on Windows and takes it out, keeping the order of everything else. And writes the script that installs the hook inside WSL. Unit-tested. |
| `crates/rustyisland/src/win/claude.rs` | The watcher: a thread that reads the folder when Windows reports a change in it, deletes what has expired, and sends the sessions to the views. What a click does: delete a session's file, bring its window to the front. The switches as they are now, with their file. The folder for answers, with the island's acknowledgement of each request. And what is known of the hook in each place Claude Code runs in, with the installing of it. |
| `crates/rustyisland/src/win/claude_hook.rs` | The island's program as Claude Code's hook on Windows: reads the event, applies the rules to the session's file, waits for an answer where the island may give one. And `claude-install`, which writes the settings, and the installing of the hook inside WSL: the program carries `claude-hooks/state.sh` and `install.sh` with it as they were when it was built. |
| `crates/rustyisland/src/app/claude.rs` | The view's share: what the island is told of the sessions, the news it raises, the closed island, a click on a session, and the tab's switch in the Settings tab. A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it. |
| `crates/rustyisland/src/app/claude/tab.rs` | The Claude tab: its icon in the tab bar, the line on top, the cards, Allow and Deny on a card, the "Popups" switch in its header, and the lines of the empty tab that connect Claude Code. |
| `crates/rustyisland/src/app/claude/toast.rs` | The card for a session's news where the island peeks, and the size it gives the peek. |
| `crates/rustyisland/src/app/claude/art.rs` | Your own pictures for the rings, from a folder beside the island's settings: reading them, and stepping through an animated one. |
| `crates/rustyisland/src/app/claude/ring.rs` | The ring around a session's icon, the programs' icons as Windows has them, and Claude's mark from a file on the PC. |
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
| `crates/island-core/src/state.rs` | the `Claude` variant of `Tab` | the fork's tab |
| `crates/island-core/src/settings.rs` | one arm in `tab_key` | the `match` over `Tab` has no catch-all arm; the tab has no key there, its switch is the fork's own |
| `crates/island-core/src/geometry.rs` | one arm in `open_height` | how tall the open island is for the tab's cards |
| `crates/rustyisland/src/main.rs` | an early return at the top of `main` | started by Claude Code as its hook, or to register it, the program does that and ends without starting the island |
| `crates/rustyisland/src/win/mod.rs` | one `pub mod claude;` line | makes the watcher part of the crate |
| `crates/rustyisland/src/win/mod.rs` | one `pub mod claude_hook;` line | makes the hook part of the crate |
| `crates/rustyisland/src/win/mod.rs` | the `Claude` variant of `Event` | what the watcher sends to the views |
| `crates/rustyisland/src/win/mod.rs` | one arm in `kept` | a view opened later (a monitor plugged in) gets the sessions too |
| `crates/rustyisland/src/app.rs` | one `win::claude::spawn` call in `run` | starts the watcher beside upstream's |
| `crates/rustyisland/src/app.rs` | one arm in `drain` | hands the watcher's news to the view (the `match` over `Event` has no catch-all arm, so the new variant needs one) |
| `crates/rustyisland/src/app.rs` | one `mod claude;` line | makes `app/claude.rs` part of the crate |
| `crates/rustyisland/src/app.rs` | an early return at the top of `open_notif` | a click on a session's notification must not go to upstream's "start the app that sent it" |
| `crates/rustyisland/src/app.rs` | an early `return true` at the top of `mini_active` | a waiting session keeps the closed island in its wider shape, and on screen where it is hidden; a session at work widens it while upstream has nothing to show there |
| `crates/rustyisland/src/app.rs` | one `else if` arm in `render`, before the arm that draws the closed island's contents | draws the session there in the place of upstream's contents |
| `crates/rustyisland/src/app.rs` | one call at the end of `live` | gives the peek the size of the fork's card while the news is a session's: every user of the island's shape takes it from there |
| `crates/rustyisland/src/app.rs` | one `else if` arm in `render`, before the arm that draws a notification's peek | draws the fork's card there |
| `crates/rustyisland/src/app.rs` | one call in `poll`, after the island's state has ticked | opened from a session's card, the island shows the fork's tab and not Notifications, where upstream lands from a peek |
| `crates/rustyisland/src/app.rs` | one `claude::with_tab` call where a view is made, and one in `apply_settings` | puts the fork's tab among the island's, last before the gear |
| `crates/rustyisland/src/app.rs` | one arm in the `match` of `tab_bar`, and one line after its loop | the `match` has no catch-all arm; the line adds the tab's icon |
| `crates/rustyisland/src/app.rs` | one arm in `body` | draws the tab's page |
| `crates/rustyisland/src/app.rs` | one arm in the `match` of the Settings tab's row of tabs | the `match` has no catch-all arm; the tab's switch is the fork's own, at the end of that row |
| `crates/rustyisland/src/app.rs` | one call in `render`, after upstream asks for its next frame | keeps the island drawn anew while a ring of the fork's turns or a time counts |
| `crates/rustyisland/src/app.rs` | a `continue` at the top of the loop in `notifications_body` | a session's notification is not listed among the notifications; its card says the same |
| `crates/rustyisland/src/app.rs` | an early return at the top of `rows_in_tab` | the height of the open island counts the tab's cards, and not a session's notification |
| `crates/rustyisland/src/app.rs` | one line in `settings_body`, after the loop that fills the row of tabs | puts the switch of the fork's tab after the switches of the island's own tabs |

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

**More about the session.** A hook also writes what it knows of these. Each may be missing, and one that holds a value
of another kind counts as missing.

| Field | Meaning |
| --- | --- |
| `host` | The program the session runs in: `vscode`, `terminal` or `desktop`. |
| `title` | Claude Code's own name for the session, once it has one. |
| `model` | The model's id, as Claude Code names it (`claude-haiku-5-5`). |
| `mode` | The permission mode, as Claude Code names it (`default`, `acceptEdits`, `plan`, `auto`). |
| `tool`, `target` | While `working`: the tool that started last, and the first line of its command, file or address. While `waiting_permission`: the tool that waits and the whole of what it wants to do, with its line breaks, up to 2000 characters. |
| `options` | While `waiting_question`: the answers the question offers. |
| `elapsed` | Whole seconds from the user's last prompt to the writing of the file. The island counts back from the file's time, so a hook's clock is never compared with Windows'. |
| `context_used`, `context_size` | The tokens in the context window after the last answer, and the window's size. |
| `ask`, `ask_wait` | While `waiting_permission`: the island may answer this request, see "Answers" below. |

The hook on Windows also keeps an object `hook` in the file, for itself: what it needs again at the session's next
event.

**Answers.** The island can allow or deny a permission request. The hook that wrote the request waits for that, and
Claude Code shows its own prompt meanwhile; the answer that comes first counts.

1. While the island takes answers (the switch `answers`, and "Claude" on), it keeps a folder `answers` inside `claude`.
   A hook offers a request only where it finds that folder.
2. The hook writes the session's file with `"ask"`, an id of 32 hexadecimal digits drawn at random for this one
   request, and `"ask_wait"`, the seconds it will wait (3600).
3. The island acknowledges with an empty file `answers/<id>.seen`. If that does not come within two seconds, the hook
   writes the file again without `ask` and ends: the request is then answered in the session's own window only.
4. The island answers with `answers/<id>.json`, written under another name and renamed into place:
   `{"v":1,"id":"<id>","behavior":"allow"}`, or `"deny"`. The hook hands the decision to Claude Code, which takes its
   own prompt away, and writes the session back to `working`. A file that does not name the request is deleted unread.
5. The hook also ends its wait, and removes both files, when the request is answered in the session's own window, when
   a later event shows that the session has moved on, and when the session ends.

Whoever can write into the island's folder as you can answer a request this way. Those are the programs that could as
well change Claude Code's settings, so the folder is no new way in; and a session that may write anywhere without
asking could answer itself, but such a session asks for little anyway. The id makes sure that an answer meant for one
request is never taken for another. `answers = false` in `claude.toml` switches all of this off: the folder goes, and
no hook waits.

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
the table below and hands it the event as JSON; the hook works out the session's state and writes the file. It always
exits 0, so it cannot block or fail a session; it prints nothing but the decision of a permission request that the
island answered; and where the island's folder does not exist it writes nothing.

**Installing.** Inside WSL, from a checkout of this fork:

```sh
claude-hooks/install.sh            # install, or update an earlier install
claude-hooks/install.sh --remove   # take it out again
```

The installer copies the hook to `~/.claude/hooks/rustyisland-state.sh` and adds fourteen entries to
`~/.claude/settings.json` (or to the one in `$CLAUDE_CONFIG_DIR`): one for each of twelve events, and two more, for
`PreToolUse` and `PostToolBatch`, that Claude Code runs in the background and does not wait for (`"async": true`). The
entry for `PermissionRequest` may run for an hour, because the hook can wait there for the island's answer; the others
have five seconds. Other hooks and settings stay as they are and keep their order; only the layout of the file changes,
because `jq` writes it anew. The file as it was before the hook came is kept beside it as
`settings.json.before-rustyisland`, and a later update does not write over that copy. Installing a second time changes
nothing, and the entries of an earlier build of this fork are replaced. `--remove` takes out the entries that run this
hook and no others, and deletes the hook and what it keeps in memory.

The "Connect" button of the island's empty Claude tab runs the same installer, in WSL's default distribution and for
the folder that island reads: the island's program carries the two scripts with it, unpacks them inside WSL into a
temporary folder, runs the installer and takes the folder away. It carries them as they were when it was built, so a
newer hook comes with a newer build of the island. WSL is started for it if it is not running. Claude Code in another
distribution is connected with the commands above.

**One entry is not always written.** Claude Code 2.1.319 does not know the event `Interrupt`: with an entry for it in
the settings, it stops at its start in a terminal with a "Settings Warning" that has to be confirmed. 2.1.358 takes the
entry. All the Claude Code programs on one side read the same settings and can be of different versions, so the
installer asks `claude --version` and reads the version in the name of each folder of the Visual Studio Code extension
(`~/.vscode-server/extensions/anthropic.claude-code-<version>-...`), and writes the `Interrupt` entry only when it
found at least one and every one is 2.1.358 or later. It says when it leaves the entry out; run it again after an
update of Claude Code. Without the entry, a turn you interrupt shows as at work until the session's next prompt.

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
| `Interrupt`, where Claude Code knows the event | `idle` | |
| `SessionEnd` | the file is deleted | |

"The first line" is the first line that has text and is not a markdown heading, without its markup. A tool call that
finishes while another one waits (a second call of the same batch, a subagent's) changes nothing.

**What is at work.** The two background entries run the hook as `state.sh <folder> --activity`. When a tool starts
while the session works, the file gets its `tool` and `target`; when a batch of tools ends, they go again. Nothing
waits for these runs, and they cannot disturb the states in the table: each one takes the file as the other entries
last wrote it, under the writers' lock and only while the session works, and whatever the other entries write next
takes its place. Claude Code does not say in which order it runs background hooks, so a tool may stay shown a little
longer than it ran.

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

Where the hook waits for the island's answer (see "Answers" under "The state files"), it closes the gap for every
tool. Several times a second it reads the file that Claude Code itself keeps about the running session,
`~/.claude/sessions/<pid>.json`, which says `"status":"waiting"` while a prompt is open; when that changes, the prompt
was answered in the session's own window and the session is `working` again. That file is not documented either.
Where it is missing or says nothing, the two ways above remain.

**What it costs.** A tool call that changes nothing, which is what most calls are, costs what starting a script costs
in WSL 2: Claude Code measured 7 ms for the hook there, and in a loop of made-up events the hook took as long as a
script that does nothing but read its input. A call that changes the state starts `jq` once, about 15 ms more, and the
write to the Windows drive comes after the hook has returned. The line in the env file adds 1.5 ms to a Bash command.
The two background runs take 30 to 70 ms each, which nothing waits for.

**What it keeps.** One small file in memory for each session, in `$XDG_RUNTIME_DIR/rustyisland-claude` (or `/dev/shm`):
the last state, so that the many events that change nothing end early, the call that waits, the model, when the prompt
came and the last count of the context. It goes when the session ends.

**Limits.**

- One waiting call is remembered for each session. When two prompts are open at once (two subagents), the island names
  the later one and stops saying "waits" when that one is answered; only the later one can be answered in the island.
- The hook waits for the island's answer only in a session that a program hosts: the extension of Visual Studio Code,
  the desktop app, a script. There Claude Code shows its own prompt at once and takes the answer that comes first.
  Whether a terminal shows its prompt while a hook still runs has not been checked, so in a terminal the hook does not
  wait, and the island offers no answer.
- A session in auto mode asks less: Claude Code decides most tool calls itself, and for those no `PermissionRequest`
  comes. The island then shows the session as working until it is done. Seen with the check command above in the
  Visual Studio Code extension.
- A session that is killed says nothing. Its file stays until it expires (see "Ageing") or you take it off the list.
- A session without a window (`claude -p` in a script) is a session too: it is listed while it runs, and its "done"
  goes when its process ends.
- Claude Code hands its own notices to a session as prompts: the result of a background task, the message of an agent.
  They come in the middle of a turn or start one, and change neither the line of the session's last real prompt nor
  its time, which goes on counting from that prompt. So where a background task ends an hour after the answer, the
  turn it starts shows more than an hour. A prompt of your own starts the time anew, also in the middle of a turn.
- A notice is known by how it starts: a tag in small letters without an underscore, as in `<task-notification>` or
  `<agent-message from="...">`. A prompt of yours that starts with such a tag (`<div class="x"> why is this off?`) is
  taken for one, and the line and the time stay those of the prompt before.
- Where the hook has not seen the prompt (it was installed in the middle of a turn), the time counts from the first
  event it sees the session at work with.
- A subagent's tools are the session's tools to a hook: while one runs, the file names the subagent's model.

**Checked with** Claude Code 2.1.358 in WSL 2, in sessions without a terminal that a program drove over the
`stream-json` protocol and whose permission requests it answered: allowed, refused, asked a question, interrupted.
Also in one session of the Visual Studio Code extension: its start, a prompt, a question that was asked and answered,
and the end of each answer came to the island as `idle`, `working`, `waiting_question` and `done`. Not checked: a
permission prompt answered by a person, in the terminal or in Visual Studio Code. `StopFailure`, `PermissionDenied` and
`PostToolUseFailure` are in the table by Claude Code's documentation; they did not come up.

The fields added later, the background runs and the answers were checked in four more such sessions, with the test
in the island's place. The tool at work came and went. A request was allowed through the `answers` folder, and another
denied: each was applied within a third of a second, and Claude Code took back the prompt it had sent to the program.
A request that the program answered instead was `working` again 0.2 seconds later, before its command had started.
No hook was left running afterwards, and the count of the context came out of a real transcript. Three things showed
about Claude Code on the way: it sends the program its prompt before the hook has even started; it obeys a hook's
decision at once; and it does not stop a hook whose answer it no longer needs, which is why the hook watches for that
itself. Not checked: any of this with a person answering in Visual Studio Code or in the desktop app; what those two
do on their screens when a hook decides; and a session's title, since the test sessions only had derived names.

The installer was then run for real over an install of an earlier build: fourteen entries in the place of twelve, the
other hook and every other setting as they were, and the copy of the settings from before the first install left
alone. Not checked since: a session in Visual Studio Code or in a terminal in WSL with the new hook.

## Claude Code on Windows

A script is no hook there. The hook runs at every tool call, so it has to start fast, and on Windows a script does not:
starting PowerShell takes 0.7 seconds on the PC this was written on, Git Bash 0.06 to 0.1, and neither `jq` nor `flock`
is there. So on Windows the hook is the island's own program. Started as `rustyisland.exe claude-hook <folder>`, it
reads the event, applies the same rules as `state.sh` (`crates/island-core/src/claude/hook.rs`, unit-tested) to the
session's file, and ends before the island proper would start. It writes `"source": "windows"`.

**Installing.** With the island's program where it is to stay (see "A build in a folder of its own"):

```powershell
& "$env:LOCALAPPDATA\rustyisland-claude\current\rustyisland.exe" claude-install | Out-Host
& "$env:LOCALAPPDATA\rustyisland-claude\current\rustyisland.exe" claude-install --remove | Out-Host
```

`| Out-Host` makes PowerShell wait for a program that has no console, and shows what it says. The first line adds one
entry for each of twelve events to `%USERPROFILE%\.claude\settings.json` (or to the one in `CLAUDE_CONFIG_DIR`); the
second takes them out. An entry names the program and its arguments apart, so Claude Code starts it without a shell:

```json
{"type": "command", "command": "C:\\...\\rustyisland.exe", "args": ["claude-hook", "C:\\...\\rustyisland\\claude"],
 "timeout": 5, "async": true}
```

Ten of the twelve run in the background (`"async": true`): Claude Code does not wait for them, so the hook costs a
session no time. The entry for `PermissionRequest` is waited for, for up to an hour, because the hook may answer the
request; the one for `SessionEnd` is waited for because a session that is ending would not let a background hook
finish. Everything else in the settings keeps its value and its place, down to the order of the keys, and the file as
it was before the hook came is kept beside it as `settings.json.before-rustyisland`. Installing a second time changes
nothing.

The entry for `Interrupt` is left out where an older Claude Code would stop over it, as the installer for WSL does it
(see "One entry is not always written" under "The hook"). On Windows the versions looked at are the `claude` command's,
the ones in the names of the extension's folders
(`%USERPROFILE%\.vscode\extensions\anthropic.claude-code-<version>-...`) and of the desktop app's own copies
(`%LOCALAPPDATA%\Claude-Data\...\claude-code\<version>`). The program says which version made it leave the entry
out; then eleven entries are written and not twelve.

These settings are read by Claude Code in a terminal, by the extension of Visual Studio Code for a folder on Windows,
and by the Claude desktop app for its local sessions. One install serves the three.

The "Connect" button of the island's empty Claude tab does what the first line does, for the island it is pressed in.
Pressed in a second copy of the island, it makes that copy the hook.

**When the island moves.** An entry names the program by its path. A newer version in another folder, which is how the
store updates, would leave the entries pointing at a program that is gone. So the island looks when it starts: if the
program the entries name is no longer there, it writes them again for itself, and says so in its log. It does nothing
while that program exists, so a second copy of the island, started beside the one in use, takes nothing over.

**Out of order.** Hooks that run in the background can overtake each other, and Claude Code does not say in which
order it starts them. So the rules do not count on the order: a tool that starts while a request waits changes nothing,
an event that arrives after the answer's end does not bring the session back to work, and the call a request is about
is recognized by its id or, where that did not arrive first, by what it says. One hook of a session runs at a time,
under a lock that Windows keeps by name.

**What it keeps.** Nothing outside the session's file. What the hook needs again at the next event (the prompt and
when it came, the call that waits) stands in the file's `hook` object, which the island does not read.

**When you allow a call.** There is no env file to call the hook from, as in WSL. Where the hook waits for the
island's answer, it notices an answer given in the session's own window as `state.sh` does, through Claude Code's own
file about the session (here `%USERPROFILE%\.claude\sessions\<pid>.json`), and it ends when Claude Code's process ends.
Where it does not wait (a terminal, or the island not running), a call that was allowed shows as waiting until it has
finished.

**What it costs.** On the PC this was written on, starting the island's program as the hook took about 50 ms longer
than starting a small program that comes with Windows (140 ms against 90, each started twenty times from a script; an
event that carried 5 MB took 180). Nothing waits for that but a permission request, whose prompt Claude Code has shown
by then, and the session's end.

**Checked with** Claude Code 2.1.319 on Windows, in four sessions without a terminal that a program drove over the
`stream-json` protocol, with the hook registered in the form above in a settings file of the test's own and the test in
the island's place. A session's start, its prompt, the tool at work, the request, the answer's end and the session's
end came as `idle`, `working`, `waiting_permission`, `working`, `done` and the file's removal. A request was allowed
through the `answers` folder and another denied, each applied within 0.2 seconds; a request that the program answered
instead was `working` again 0.25 seconds later. No hook was left running. That version of Claude Code gives its hooks
no model, so the files named none. `claude-install` was run on a made-up settings folder: it added the twelve entries
behind another hook that stood there, changed nothing the second time, and `--remove` gave back what the settings had
said, keys in their order.

Then for real, on the PC this was written on. `claude-install` wrote its entries into the Windows user's settings and
left everything else as it was. A session of the desktop app (Claude Code 2.1.358) that was already running took the
hook up without being started again, and came to the island with its title, its model and mode, and each tool at work.
A session in a terminal (Claude Code 2.1.319), started with a prompt, stopped at first over the entry for `Interrupt`:
that is how the rule for that entry came about. With eleven entries it started as it always had, and came as `idle`,
`working` with its prompt, the tool it read a file with, and `done`; closing its terminal left its file behind, as a
session that is killed does. Not checked: a session of the extension of Visual Studio Code on a Windows folder; a
request answered in the island by a person, in any real window; and the entries following the island to another
folder.

## What was tried and taken out

**How much of the plan is used.** For a while the tab had a line with the five hours and the week, each with a bar and
the time until it starts anew. It is gone again, because no program on the PC can get current figures:

- Claude Code keeps a copy of the figures in its own config file (`~/.claude.json`, under `cachedUsageUtilization`).
  That copy is written when `/usage` is opened in a terminal session, and at no other time that was found: starting a
  session does not refresh it. On the PC this was written on it was between one and eighteen hours old, so the line
  showed old figures more often than not.
- A status line command is handed current figures (`rate_limits`), but only in a terminal session, and only from that
  session's last answer. The extension for Visual Studio Code and the desktop app run no status line.
- No hook event carries them, and no command prints them.
- What is left is to ask Anthropic's servers with the account's sign-in, as Claude Code does. The island does not
  read the sign-in.

The commits are in the history (`git log --grep "plan's"`), should one of these change.

## The icons

Nothing of Anthropic's is in this repository. What the island shows of Claude, it takes from your PC when it runs:

- **Claude's mark** comes from a file: `claude-icon.svg` in the island's data folder, if you put one there; else the
  mark that comes with Claude Code's extension for Visual Studio Code
  (`%USERPROFILE%\.vscode\extensions\anthropic.claude-code-*\resources\claude-logo.svg`). It is drawn in one colour:
  in the tab bar in the plain colours of the other tabs' icons, and on the card that peeks and in the closed island in
  Claude's own warm colour. Where neither file is there, a plain star from the island's own icon set stands in.
- **The icon inside a ring** is the program's own, as Windows shows it in the Start menu: Visual Studio Code, Windows
  Terminal, the Claude app. A program that is not installed, and a session whose program the hook could not tell, get
  a plain glyph.

- **Your own pictures** can stand inside the ring in the place of Claude's mark, on the card that peeks and in the
  closed island: put `working`, `waiting` or `done` into a folder `claude-art` in the island's data folder
  (`%APPDATA%\rustyisland\claude-art\working.gif`), as a GIF, PNG, WebP, JPEG or BMP. A GIF with several frames
  plays, at up to fifteen pictures a second; with "Reduce motion" its first frame stands still. A picture is drawn
  round, is kept at 96 px on a side at most, and a file over 8 MB is not read. The folder is read when the island
  starts. The cards of the tab keep the program's icon inside their rings.

The colours are the fork's own choice: a warm one for a session at work, amber for one that waits, green for one that
has finished.

## Order of the list

The sessions that wait for you come first, the one that has waited longest on top. Then the finished ones, the working
ones and the idle ones, each group with the latest on top. Sessions that have faded come last.

## The session's window

A click on a session brings the window it runs in to the front. Which one that is goes by the program the hook named
in `host`:

- **The Claude desktop app**: the app itself, the way upstream brings an app forward whose notification was clicked.
  Nothing says which of its sessions to show.
- **A terminal**: the window of Windows Terminal that was used last. Nothing says which of its tabs the session has,
  and no terminal is started where none is open. A terminal inside Visual Studio Code is found as the editor is.
- **Visual Studio Code**, and a session whose program is not known: the editor's window, found by its title.

The editor's window is looked for among the windows on the desktop, by title, from the one used last to the one used
longest ago:

- A session from WSL (`source` is `wsl:Ubuntu`) belongs to the window whose title has "*project* [WSL: Ubuntu]" as a
  part between its " - ". That is how Visual Studio Code, and the editors built on it, name a folder opened in WSL:
  "main.rs - api-server [WSL: Ubuntu] - Visual Studio Code".
- Any other session belongs to a window of Visual Studio Code whose title has the project as such a part:
  "main.rs - api-server - Visual Studio Code".

Upper and lower case do not matter. No editor's window is found for a workspace of several folders (its window is named
after the workspace), and where `window.title` has been set to something else.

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

A running island keeps its program file open, and so does Claude Code whenever it runs the program as its hook: for
a moment at each event, and for as long as a permission request waits for the island's answer. Windows lets an open
file be renamed but not written over. So to put a newer build in its place, close the island and move the old program
aside:

```powershell
$dir = "$env:LOCALAPPDATA\rustyisland-claude\current"
& "$dir\rustyisland.exe" --quit
Start-Sleep -Seconds 2
Remove-Item "$dir\rustyisland.old*.exe" -ErrorAction SilentlyContinue
Rename-Item "$dir\rustyisland.exe" "rustyisland.old.$(Get-Date -Format yyyyMMddHHmmss).exe"
Copy-Item target\release\rustyisland.exe $dir
explorer "$dir\rustyisland.exe"
```

The fourth line clears away the program of the update before, where nothing has it open any more. (Without the
renaming, the copy fails every now and then with "being used by another process": that was a session's hook.)

To go back to upstream's build, close the island, delete the folder, install rustyisland from the store and open it from
its card: it writes the sign-in script anew as well.

Checked on Windows 11 with this folder: the first start rewrote the sign-in script to name it, the Run entry's command
started the island from it, and the lines for a newer build ran as written, also while a session's hooks were at work. Signing out and in again was not part of
the check, and neither was going back to upstream's build.

## Moving to a new upstream release

```powershell
git fetch upstream --tags
git tag -a claude-v1.0.6 claude-integration -m "The fork on upstream 1.0.6"   # the release the fork stands on now
git push origin claude-v1.0.6
git switch main
git merge --ff-only upstream/main
git push origin main
git switch claude-integration
git rebase main
```

The second and third line keep the fork as it was on the older release; take the number of the release it stands on,
which is the `version` in `Cargo.toml`. `git rebase` then writes the fork's commits anew on top of the new release, so
nothing of the old line is lost when `claude-integration` is pushed over it at the end. `git rebase --abort` gives up
half way and puts the branch back as it was.

A conflict can only come up in the commits that touch upstream's files (the table above). Those commits are small and
hold nothing but the hook-in lines: take upstream's side of the file, put the marked lines back in, and continue the
rebase. From 1.0.5 to 1.0.6 there was one, in the Settings tab's row of tabs, which upstream had rebuilt. From 1.0.6 to
1.0.7 there was one, in `poll`, where upstream now goes back to a default tab: the fork's call stands after upstream's
lines, or the default tab would win over the fork's when the island opens from a session's card. A release
can also take away the room the fork's own parts stood in, as that one did for the two switches; that is then a
change to the fork's own files, in a commit of its own on top. Then check the result the way upstream's CI does:

```powershell
cargo test --workspace
cargo build --release -p rustyisland
```

Then put the new build in the place of the one that runs, with the lines for a newer build under "A build in a folder
of its own", and push the branch over its older self:

```powershell
git push --force-with-lease origin claude-integration
```
