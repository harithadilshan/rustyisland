//! Claude Code sessions as the island shows them: which are working, which wait for the user, which have finished.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! Each session keeps one small JSON file in a folder of the island's data folder; a hook of Claude Code writes it and
//! the app crate watches the folder. Pure: a file's text and the times are passed in, so the rules are tested on any
//! machine.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod hook;
pub mod setup;
pub mod usage;

/// The version of the file format this build reads. A file that names another one is skipped, not guessed at.
pub const PROTOCOL: u32 = 1;

/// A session that does not wait for the user and has not been written for this long is old news: dimmed, below the rest.
pub const FADE_SECS: u64 = 3600;
/// A file not written for this long is dropped: its session has most likely died without saying so.
pub const EXPIRE_SECS: u64 = 24 * 3600;

const MAX_ID: usize = 128;
const MAX_NAME: usize = 64;
const MAX_PATH: usize = 512;
const MAX_DETAIL: usize = 240;
const MAX_TITLE: usize = 80;
/// A command that waits for permission is shown whole, so that nothing is allowed unread: this much of it is kept.
const MAX_TARGET: usize = 2000;
const MAX_OPTIONS: usize = 6;
const MAX_ASK_ID: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Claude is working on a prompt.
    Working,
    /// A tool call waits for the user to allow or deny it.
    WaitingPermission,
    /// Claude asked the user a question.
    WaitingQuestion,
    /// The answer is there and the session waits for the next prompt.
    Done,
    /// Open, with nothing asked of it yet.
    Idle,
}

impl State {
    /// The session cannot go on until the user answers it.
    pub fn waiting(self) -> bool {
        matches!(self, State::WaitingPermission | State::WaitingQuestion)
    }
}

/// The program a session runs in: what its row shows as an icon, and whose window a click brings to the front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Host {
    /// The hook could not tell, or it is a program this build has no name for.
    #[default]
    Unknown,
    /// The extension of Visual Studio Code, or a terminal inside that editor.
    VsCode,
    Terminal,
    /// The Claude desktop app.
    Desktop,
}

impl Host {
    fn named(name: &str) -> Host {
        match name {
            "vscode" => Host::VsCode,
            "terminal" => Host::Terminal,
            "desktop" => Host::Desktop,
            _ => Host::Unknown,
        }
    }
}

/// A permission request the island itself may answer: the hook that wrote the file waits for the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// Names the request. The answer is a file called after it, so it holds letters, digits, `-` and `_` only.
    pub id: String,
    /// For how many seconds from the file's writing the hook waits. After that only the session's own window answers.
    pub wait: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub state: State,
    /// The project folder's name: what a row is called while the session has no title.
    pub project: String,
    /// The session's working directory, as the session itself sees it (`/home/me/app` in WSL, `C:\src\app` on Windows).
    pub cwd: String,
    /// One line about the state: the command that waits for permission, the question, the start of the answer.
    pub detail: String,
    /// Where the session runs: `wsl:<distro>` or `windows`.
    pub source: String,
    /// When its file was last written, in Unix seconds.
    pub updated_at: u64,
    pub host: Host,
    /// Claude Code's own name for the session, once it has one.
    pub title: String,
    /// The model's id, as Claude Code names it (`claude-haiku-5-5`).
    pub model: String,
    /// The permission mode, as Claude Code names it (`default`, `acceptEdits`, `plan`, `auto`).
    pub mode: String,
    /// The tool at work, or the one that waits for permission.
    pub tool: String,
    /// What that tool works on: the command, the file, the pattern. Line breaks are kept, a command has its own.
    pub target: String,
    /// The answers a question offers.
    pub options: Vec<String>,
    /// Seconds from the prompt to the writing of the file.
    pub elapsed: Option<u64>,
    /// Tokens in the context window after the last answer, and the window's size.
    pub context: Option<(u64, u64)>,
    pub ask: Option<Ask>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    /// Not JSON, a field of the wrong type, or a state this build does not know.
    #[error("not a session file: {0}")]
    Malformed(String),
    #[error("protocol {0}, this build reads {own}", own = PROTOCOL)]
    Protocol(u32),
    #[error("no session id")]
    NoId,
}

/// Reads one session file. `updated_at` is the file's modification time: Windows stamps it with the clock the island
/// reads, whoever wrote the file, so a WSL clock that has drifted cannot age a session.
///
/// Only `v`, `session_id` and `state` are required. Fields this build does not know are ignored, so a newer hook may
/// add some without a new protocol version. The fields added after the first build (`host` and below) are read with
/// the same leniency: one of them with a value of another kind counts as left out, and the session is still shown.
pub fn parse(text: &str, updated_at: u64) -> Result<Session, ParseError> {
    #[derive(Deserialize)]
    struct Version {
        v: u32,
    }
    #[derive(Deserialize)]
    struct File {
        session_id: String,
        state: State,
        #[serde(default)]
        project: String,
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        detail: String,
        #[serde(default)]
        source: String,
        #[serde(flatten)]
        more: serde_json::Map<String, serde_json::Value>,
    }
    // Windows tools put a byte order mark in front of a file written by hand.
    let text = text.trim_start_matches('\u{feff}');
    let malformed = |e: serde_json::Error| ParseError::Malformed(e.to_string());
    // The version first: what the other fields mean depends on it.
    let Version { v } = serde_json::from_str(text).map_err(malformed)?;
    if v != PROTOCOL {
        return Err(ParseError::Protocol(v));
    }
    let f: File = serde_json::from_str(text).map_err(malformed)?;
    let id = one_line(&f.session_id, MAX_ID);
    if id.is_empty() {
        return Err(ParseError::NoId);
    }
    let cwd = one_line(&f.cwd, MAX_PATH);
    let mut project = one_line(&f.project, MAX_NAME);
    if project.is_empty() {
        project = one_line(folder_name(&cwd), MAX_NAME);
    }
    let text = |key: &str| f.more.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let number = |key: &str| f.more.get(key).and_then(|v| v.as_u64());
    let options = f.more.get("options").and_then(|v| v.as_array()).map(Vec::as_slice).unwrap_or_default();
    let ask_id = text("ask");
    let ask_named = !ask_id.is_empty()
        && ask_id.len() <= MAX_ASK_ID
        && ask_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    Ok(Session {
        id,
        state: f.state,
        project,
        cwd,
        detail: one_line(&f.detail, MAX_DETAIL),
        source: one_line(&f.source, MAX_NAME),
        updated_at,
        host: Host::named(text("host")),
        title: one_line(text("title"), MAX_TITLE),
        model: one_line(text("model"), MAX_NAME),
        mode: one_line(text("mode"), MAX_NAME),
        tool: one_line(text("tool"), MAX_NAME),
        target: block(text("target"), MAX_TARGET),
        options: options
            .iter()
            .filter_map(|o| o.as_str())
            .map(|o| one_line(o, MAX_NAME))
            .filter(|o| !o.is_empty())
            .take(MAX_OPTIONS)
            .collect(),
        elapsed: number("elapsed"),
        context: number("context_used").zip(number("context_size")).filter(|(_, size)| *size > 0),
        // only a request that waits can be answered, and only while its id can name a file
        ask: (f.state == State::WaitingPermission && ask_named)
            .then(|| Ask { id: ask_id.to_string(), wait: number("ask_wait").unwrap_or(0) }),
    })
}

/// The last folder of a path, whichever way its slashes lean.
fn folder_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("")
}

/// `text` as one line of at most `max` characters: line breaks and control characters become spaces, a run of spaces
/// becomes one, and what does not fit ends in an ellipsis. A hook passes on whatever a command or an answer contains.
fn one_line(text: &str, max: usize) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut line = String::new();
    for word in spaced.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if line.chars().count() <= max {
        return line;
    }
    let mut cut: String = line.chars().take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// `text` with its line breaks kept and at most `max` characters: a command is shown as it was written. Other control
/// characters become spaces, the end of a line loses its spaces, and what does not fit ends in an ellipsis.
fn block(text: &str, max: usize) -> String {
    let mut out = String::new();
    for line in text.replace("\r\n", "\n").split(['\n', '\r']) {
        if !out.is_empty() {
            out.push('\n');
        }
        let line: String = line.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        out.push_str(line.trim_end());
    }
    let out = out.trim_matches('\n');
    if out.chars().count() <= max {
        return out.to_string();
    }
    let mut cut: String = out.chars().take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// What a session that works is doing, from the tool it last started. The view puts it into words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity<'a> {
    /// No tool yet: it reads the prompt or writes its answer.
    Thinking,
    /// A command, by its first line.
    Running(&'a str),
    /// A file, by its name.
    Editing(&'a str),
    Reading(&'a str),
    Searching,
    Browsing,
    /// Any other tool, by its name (an MCP tool by its server's).
    Using(&'a str),
}

/// A model's id as people say it: "Haiku 5.5" for `claude-haiku-5-5`, "Sonnet 3.5" for `claude-3-5-sonnet-20241022`.
/// An id of another make comes back as it is.
pub fn model_name(id: &str) -> String {
    let id = id.trim();
    let capitalized = |word: &str| format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..]);
    let Some(at) = id.rfind("claude-") else {
        // a family's name alone is how Claude Code lets a model be chosen ("haiku")
        let family = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphabetic());
        return if family { capitalized(id) } else { id.to_string() };
    };
    // a provider's prefix stood in front (`us.anthropic.claude-…`); a note may stand behind (`[1m]`, `:0`)
    let core = &id[at + "claude-".len()..];
    let core = core.split(['[', '@', ':']).next().unwrap_or(core);
    let mut family = "";
    let mut numbers = Vec::new();
    for part in core.split('-') {
        let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if digits && part.len() <= 2 {
            numbers.push(part);
        } else if !digits && family.is_empty() && !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphabetic()) && part != "latest" {
            family = part;
        }
        // anything else is a date or a note
    }
    if family.is_empty() {
        return id.to_string();
    }
    let mut name = capitalized(family);
    if !numbers.is_empty() {
        name.push(' ');
        name.push_str(&numbers.join("."));
    }
    name
}

impl Session {
    /// What its row is called: the session's title, or its project while it has none.
    pub fn name(&self) -> &str {
        if self.title.is_empty() { &self.project } else { &self.title }
    }

    /// When the prompt it works on was sent, in Unix seconds by the clock that stamped the file. A hook's own clock is
    /// never compared with the island's: the hook says how long ago, and the file's time says from when.
    pub fn prompted_at(&self) -> Option<u64> {
        self.elapsed.map(|elapsed| self.updated_at.saturating_sub(elapsed))
    }

    /// How full the context window is, in percent.
    pub fn context_percent(&self) -> Option<u8> {
        self.context.map(|(used, size)| (used.saturating_mul(100) / size.max(1)).min(100) as u8)
    }

    /// Whether the island can still answer the permission request itself: the hook that waits for the answer gives up
    /// after the time it named.
    pub fn answerable(&self, now: u64) -> bool {
        self.ask.as_ref().is_some_and(|ask| self.age(now) < ask.wait)
    }

    pub fn activity(&self) -> Activity<'_> {
        let first_line = self.target.lines().next().unwrap_or("").trim();
        let file = folder_name(first_line);
        match self.tool.as_str() {
            "" => Activity::Thinking,
            "Bash" | "PowerShell" => Activity::Running(first_line),
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Activity::Editing(file),
            "Read" | "NotebookRead" => Activity::Reading(file),
            "Grep" | "Glob" | "LS" | "ToolSearch" => Activity::Searching,
            "WebFetch" | "WebSearch" => Activity::Browsing,
            tool => Activity::Using(tool.strip_prefix("mcp__").and_then(|rest| rest.split("__").next()).unwrap_or(tool)),
        }
    }

    /// Seconds since its file was last written.
    pub fn age(&self, now: u64) -> u64 {
        now.saturating_sub(self.updated_at)
    }

    /// Old news. A session that waits for the user never fades: it is as blocked after three hours as after three
    /// minutes.
    pub fn faded(&self, now: u64) -> bool {
        !self.state.waiting() && self.age(now) >= FADE_SECS
    }
}

/// Nothing more will come from the session whose file was last written at `updated_at`, so the file can go: that was
/// before the user signed in to Windows (`signed_in`, Unix seconds, 0 when unknown; signing out ends every session, WSL's
/// included), or [`EXPIRE_SECS`] ago. No session says that it has died, and nothing runs beside it to notice. The rule
/// needs only the file's time, so it also clears away a file this build cannot read.
pub fn expired(updated_at: u64, now: u64, signed_in: u64) -> bool {
    updated_at < signed_in || now.saturating_sub(updated_at) >= EXPIRE_SECS
}

/// Makes the list what the island shows: one entry per session (of two files that name the same session, the one written
/// last counts), the sessions that wait for the user first, the one that has waited longest on top; then the finished,
/// the working and the idle ones, and last those that have faded, each group with the latest on top.
pub fn arrange(list: &mut Vec<Session>, now: u64) {
    let place = |s: &Session| -> (u8, u64) {
        let newest_first = u64::MAX - s.updated_at;
        if s.faded(now) {
            return (4, newest_first);
        }
        match s.state {
            State::WaitingPermission | State::WaitingQuestion => (0, s.updated_at),
            State::Done => (1, newest_first),
            State::Working => (2, newest_first),
            State::Idle => (3, newest_first),
        }
    };
    list.sort_by(|a, b| a.id.cmp(&b.id).then(b.updated_at.cmp(&a.updated_at)));
    list.dedup_by(|later, first| later.id == first.id);
    list.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.id.cmp(&b.id)));
}

/// The sessions the user should hear about now: those in `now` that wait for them or have finished, and did not already
/// do so in `before` with the same detail. A file written again with nothing new in it is not news; a second question
/// after the first is.
pub fn alerts(before: &[Session], now: &[Session]) -> Vec<Session> {
    now.iter()
        .filter(|s| s.state.waiting() || s.state == State::Done)
        .filter(|s| !before.iter().any(|b| b.id == s.id && b.state == s.state && b.detail == s.detail))
        .cloned()
        .collect()
}

/// Whether a window with this title is the editor window of a session's project, so that a click on the session can
/// bring it to the front.
///
/// Visual Studio Code calls its windows "file - folder - Visual Studio Code", and a folder it has opened in WSL
/// "folder [WSL: Ubuntu]". So a session from `wsl:Ubuntu` is found by its folder with that mark, whatever the editor
/// calls itself, and any other session by its folder in a window of Visual Studio Code.
pub fn editor_window(title: &str, project: &str, source: &str) -> bool {
    if project.is_empty() {
        return false;
    }
    let title = title.to_lowercase();
    let wsl = source.strip_prefix("wsl:").filter(|distro| !distro.is_empty());
    let folder = match wsl {
        Some(distro) => format!("{project} [WSL: {distro}]").to_lowercase(),
        None => project.to_lowercase(),
    };
    // The folder as a part of its own between the title's " - ": "app" is not the folder of a window on "my-app". A
    // folder's name may hold a " - " itself, so the title is not split at them.
    let mut after_folder = title.match_indices(folder.as_str()).filter_map(|(at, _)| {
        let (before, after) = (&title[..at], &title[at + folder.len()..]);
        let whole = (before.is_empty() || before.ends_with(" - ")) && (after.is_empty() || after.starts_with(" - "));
        whole.then_some(after)
    });
    match wsl {
        Some(_) => after_folder.next().is_some(),
        None => after_folder.any(|after| after.contains(" - visual studio code")),
    }
}

/// The fork's own switches, in the island's Settings tab. They are kept in a file of their own, `claude.toml` beside
/// the island's `settings.toml`: that file is upstream's, and a build without the fork would write it back without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    /// The island shows the sessions at all.
    pub sessions: bool,
    /// A session that starts to wait or finishes opens a peek.
    pub popups: bool,
    /// A permission request can be allowed or denied in the island itself, where the session's hook waits for that.
    pub answers: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Switches { sessions: true, popups: true, answers: true }
    }
}

impl Switches {
    /// From the file's text. All are on unless the file says otherwise: a switch it leaves out, and every switch of a
    /// file that cannot be read.
    pub fn parse(text: &str) -> Switches {
        toml::from_str(text).unwrap_or_default()
    }

    pub fn to_toml(self) -> String {
        toml::to_string(&self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, state: State, updated_at: u64) -> Session {
        Session {
            id: id.into(),
            state,
            project: id.into(),
            cwd: String::new(),
            detail: String::new(),
            source: "wsl:Ubuntu".into(),
            updated_at,
            host: Host::Unknown,
            title: String::new(),
            model: String::new(),
            mode: String::new(),
            tool: String::new(),
            target: String::new(),
            options: Vec::new(),
            elapsed: None,
            context: None,
            ask: None,
        }
    }

    #[test]
    fn what_a_later_hook_adds_is_read() {
        let text = r#"{
            "v": 1,
            "session_id": "a",
            "state": "waiting_permission",
            "cwd": "/home/me/src/api-server",
            "detail": "Bash: npm run migrate",
            "source": "wsl:Ubuntu",
            "host": "vscode",
            "title": "Fix login redirect",
            "model": "claude-haiku-5-5",
            "mode": "default",
            "tool": "Bash",
            "target": "npm run migrate -- \\\n  --env staging",
            "elapsed": 192,
            "context_used": 410000,
            "context_size": 1000000,
            "ask": "k3Jx_9-a",
            "ask_wait": 3600
        }"#;
        let got = parse(text, 5000).unwrap();
        assert_eq!(got.host, Host::VsCode);
        assert_eq!(got.title, "Fix login redirect");
        assert_eq!(got.name(), "Fix login redirect");
        assert_eq!((got.model.as_str(), got.mode.as_str(), got.tool.as_str()), ("claude-haiku-5-5", "default", "Bash"));
        assert_eq!(got.target, "npm run migrate -- \\\n  --env staging");
        assert_eq!(got.elapsed, Some(192));
        assert_eq!(got.prompted_at(), Some(4808));
        assert_eq!(got.context, Some((410_000, 1_000_000)));
        assert_eq!(got.context_percent(), Some(41));
        assert_eq!(got.ask, Some(Ask { id: "k3Jx_9-a".into(), wait: 3600 }));

        let question = r#"{"v":1,"session_id":"a","state":"waiting_question","options":["Red","Blue",7,"  "]}"#;
        assert_eq!(parse(question, 0).unwrap().options, ["Red", "Blue"]);
        for (name, host) in [("terminal", Host::Terminal), ("desktop", Host::Desktop), ("emacs", Host::Unknown), ("", Host::Unknown)] {
            let text = format!(r#"{{"v":1,"session_id":"a","state":"idle","host":"{name}"}}"#);
            assert_eq!(parse(&text, 0).unwrap().host, host);
        }
    }

    #[test]
    fn a_session_without_the_later_fields_is_the_one_it_was() {
        let got = parse(r#"{"v":1,"session_id":"a","state":"working","project":"api-server"}"#, 9).unwrap();
        assert_eq!(got, Session { project: "api-server".into(), source: String::new(), ..s("a", State::Working, 9) });
        assert_eq!(got.name(), "api-server");
        assert_eq!((got.prompted_at(), got.context_percent(), got.answerable(9)), (None, None, false));
        assert_eq!(got.activity(), Activity::Thinking);
    }

    #[test]
    fn a_later_field_of_another_kind_counts_as_left_out() {
        let text = r#"{"v":1,"session_id":"a","state":"waiting_permission","host":7,"title":["x"],"tool":null,
            "target":{"command":"ls"},"options":"Red","elapsed":"12","context_used":-5,"context_size":1000,"ask":5,"ask_wait":"long"}"#;
        let got = parse(text, 9).unwrap();
        assert_eq!(got, Session { project: String::new(), source: String::new(), ..s("a", State::WaitingPermission, 9) });
        // a window of no size is no window
        let text = r#"{"v":1,"session_id":"a","state":"done","context_used":10,"context_size":0}"#;
        assert_eq!(parse(text, 0).unwrap().context, None);
    }

    #[test]
    fn a_request_is_answered_only_where_its_id_can_name_a_file() {
        let ask = |state: &str, id: &str| {
            let text = serde_json::json!({"v": 1, "session_id": "a", "state": state, "ask": id, "ask_wait": 60}).to_string();
            parse(&text, 100).unwrap()
        };
        assert!(ask("waiting_permission", "AbC-123_x").ask.is_some());
        for id in ["", "..", "../x", "a/b", r"a\b", "a.json", "a b", "é", &"x".repeat(65)] {
            assert_eq!(ask("waiting_permission", id).ask, None, "{id}");
        }
        // nothing waits: nothing to answer
        assert_eq!(ask("working", "AbC").ask, None);
        assert_eq!(ask("waiting_question", "AbC").ask, None);
        // the hook waits for a minute from the writing of the file, and no longer
        let waits = ask("waiting_permission", "AbC");
        assert!(waits.answerable(100) && waits.answerable(159));
        assert!(!waits.answerable(160));
        let unnamed = serde_json::json!({"v": 1, "session_id": "a", "state": "waiting_permission", "ask": "AbC"}).to_string();
        assert!(!parse(&unnamed, 100).unwrap().answerable(100));
    }

    #[test]
    fn a_command_keeps_its_lines() {
        let target = |text: &str| {
            let file = serde_json::json!({"v": 1, "session_id": "a", "state": "waiting_permission", "target": text}).to_string();
            parse(&file, 0).unwrap().target
        };
        assert_eq!(target("git add -A &&   \r\n\tgit commit -m x\u{7}\n\n"), "git add -A &&\n git commit -m x");
        assert_eq!(target("one\rtwo"), "one\ntwo");
        let long = target(&"word ".repeat(1000));
        assert_eq!(long.chars().count(), MAX_TARGET);
        assert!(long.ends_with("word…"), "{}", &long[long.len() - 20..]);
    }

    #[test]
    fn a_model_is_called_as_people_say_it() {
        for (id, name) in [
            ("claude-haiku-5-5", "Haiku 5.5"),
            ("claude-fable-5-2", "Fable 5.2"),
            ("claude-opus-4-1-20250805", "Opus 4.1"),
            ("claude-3-5-sonnet-20241022", "Sonnet 3.5"),
            ("claude-sonnet-4-5[1m]", "Sonnet 4.5"),
            ("us.anthropic.claude-opus-5-6-v1:0", "Opus 5.6"),
            ("claude-opus-5", "Opus 5"),
            ("claude-sonnet-latest", "Sonnet"),
            ("haiku", "Haiku"),
        ] {
            assert_eq!(model_name(id), name, "{id}");
        }
        // an id of another make is shown as it is
        for id in ["gpt-4o", "1234", "claude-20250101", ""] {
            assert_eq!(model_name(id), id);
        }
    }

    #[test]
    fn what_a_session_does_is_told_from_its_tool() {
        let doing = |tool: &str, target: &str| Session { tool: tool.into(), target: target.into(), ..s("a", State::Working, 0) };
        assert_eq!(doing("", "").activity(), Activity::Thinking);
        assert_eq!(doing("Bash", "cargo test -p island-core\n# all of it").activity(), Activity::Running("cargo test -p island-core"));
        assert_eq!(doing("PowerShell", "Get-Date").activity(), Activity::Running("Get-Date"));
        assert_eq!(doing("Edit", "/home/me/app/src/export.ts").activity(), Activity::Editing("export.ts"));
        assert_eq!(doing("Write", r"C:\src\app\notes.md").activity(), Activity::Editing("notes.md"));
        assert_eq!(doing("Read", "src/lib.rs").activity(), Activity::Reading("lib.rs"));
        assert_eq!(doing("Grep", "fn main").activity(), Activity::Searching);
        assert_eq!(doing("WebFetch", "https://example.com").activity(), Activity::Browsing);
        assert_eq!(doing("Agent", "look around").activity(), Activity::Using("Agent"));
        assert_eq!(doing("mcp__github__create_issue", "").activity(), Activity::Using("github"));
    }

    fn ids(list: &[Session]) -> Vec<&str> {
        list.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn a_hook_s_file_is_read() {
        let text = r#"{
            "v": 1,
            "session_id": "0b1c6a4e-7d0f-4c57-9d53-6f2f1c1f3a10",
            "state": "waiting_permission",
            "project": "rustyisland",
            "cwd": "/home/me/src/rustyisland",
            "detail": "Bash: cargo build --release",
            "source": "wsl:Ubuntu"
        }"#;
        let got = parse(text, 1_800_000_000).unwrap();
        assert_eq!(got.id, "0b1c6a4e-7d0f-4c57-9d53-6f2f1c1f3a10");
        assert_eq!(got.state, State::WaitingPermission);
        assert_eq!(got.project, "rustyisland");
        assert_eq!(got.cwd, "/home/me/src/rustyisland");
        assert_eq!(got.detail, "Bash: cargo build --release");
        assert_eq!(got.source, "wsl:Ubuntu");
        assert_eq!(got.updated_at, 1_800_000_000);
    }

    #[test]
    fn every_state_has_its_name() {
        for (name, state) in [
            ("working", State::Working),
            ("waiting_permission", State::WaitingPermission),
            ("waiting_question", State::WaitingQuestion),
            ("done", State::Done),
            ("idle", State::Idle),
        ] {
            let text = format!(r#"{{"v":1,"session_id":"a","state":"{name}"}}"#);
            assert_eq!(parse(&text, 0).unwrap().state, state);
        }
        assert!(State::WaitingPermission.waiting() && State::WaitingQuestion.waiting());
        assert!(!State::Working.waiting() && !State::Done.waiting() && !State::Idle.waiting());
    }

    #[test]
    fn only_the_version_the_id_and_the_state_are_required() {
        let got = parse(r#"{"v":1,"session_id":"a","state":"idle"}"#, 7).unwrap();
        assert_eq!((got.project.as_str(), got.cwd.as_str(), got.detail.as_str(), got.source.as_str()), ("", "", "", ""));
        assert!(parse(r#"{"session_id":"a","state":"idle"}"#, 0).is_err());
        assert!(parse(r#"{"v":1,"state":"idle"}"#, 0).is_err());
        assert!(parse(r#"{"v":1,"session_id":"a"}"#, 0).is_err());
        assert_eq!(parse(r#"{"v":1,"session_id":"  ","state":"idle"}"#, 0), Err(ParseError::NoId));
    }

    #[test]
    fn a_session_without_a_project_is_called_after_its_folder() {
        let named = |cwd: &str| {
            let text = format!(r#"{{"v":1,"session_id":"a","state":"working","cwd":{}}}"#, serde_json::json!(cwd));
            parse(&text, 0).unwrap().project
        };
        assert_eq!(named("/home/me/src/api-server"), "api-server");
        assert_eq!(named("/home/me/src/api-server/"), "api-server");
        assert_eq!(named(r"C:\src\web app"), "web app");
        assert_eq!(named(r"C:\src\web app\"), "web app");
        assert_eq!(named("/"), "");
    }

    #[test]
    fn another_protocol_is_skipped_not_guessed_at() {
        // a newer hook may have given the fields another meaning, or another shape
        assert_eq!(parse(r#"{"v":2,"session_id":"a","state":"idle"}"#, 0), Err(ParseError::Protocol(2)));
        assert_eq!(parse(r#"{"v":2,"session":{"id":"a"},"state":7}"#, 0), Err(ParseError::Protocol(2)));
        assert_eq!(parse(r#"{"v":0,"session_id":"a","state":"idle"}"#, 0), Err(ParseError::Protocol(0)));
    }

    #[test]
    fn fields_this_build_does_not_know_are_ignored() {
        let text = r#"{"v":1,"session_id":"a","state":"done","tool":"Bash","pid":4242,"extra":{"x":[1,2]}}"#;
        assert_eq!(parse(text, 0).unwrap().state, State::Done);
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_panic() {
        for text in ["", "{", "[]", "null", r#"{"v":1,"session_id":"a","state":"thinking"}"#, r#"{"v":"1","session_id":"a","state":"idle"}"#, r#"{"v":1,"session_id":5,"state":"idle"}"#]
        {
            assert!(matches!(parse(text, 0), Err(ParseError::Malformed(_))), "{text}");
        }
    }

    #[test]
    fn a_file_written_by_hand_on_windows_is_read() {
        let got = parse("\u{feff}{\"v\":1,\"session_id\":\"a\",\"state\":\"done\"}\r\n", 0).unwrap();
        assert_eq!(got.state, State::Done);
    }

    #[test]
    fn text_becomes_one_short_line() {
        let text = serde_json::json!({
            "v": 1,
            "session_id": "a",
            "state": "waiting_permission",
            "detail": "Bash: git commit -m \"first line\n\n\tsecond\u{7} line\"  ",
        })
        .to_string();
        assert_eq!(parse(&text, 0).unwrap().detail, "Bash: git commit -m \"first line second line\"");

        let long = serde_json::json!({"v": 1, "session_id": "a", "state": "done", "detail": "word ".repeat(200)}).to_string();
        let detail = parse(&long, 0).unwrap().detail;
        assert_eq!(detail.chars().count(), MAX_DETAIL);
        assert!(detail.ends_with("word…"), "{detail}");

        // counted in characters, not bytes
        let wide = serde_json::json!({"v": 1, "session_id": "a", "state": "done", "project": "한".repeat(100)}).to_string();
        assert_eq!(parse(&wide, 0).unwrap().project.chars().count(), MAX_NAME);
    }

    #[test]
    fn the_sessions_that_wait_come_first_and_the_longest_wait_on_top() {
        let now = 10_000;
        let mut list = vec![
            s("idle", State::Idle, now - 10),
            s("working-old", State::Working, now - 300),
            s("done-old", State::Done, now - 200),
            s("question", State::WaitingQuestion, now - 20),
            s("working-new", State::Working, now - 5),
            s("permission", State::WaitingPermission, now - 900),
            s("done-new", State::Done, now - 30),
        ];
        arrange(&mut list, now);
        assert_eq!(ids(&list), ["permission", "question", "done-new", "done-old", "working-new", "working-old", "idle"]);
    }

    #[test]
    fn two_files_for_one_session_count_once_the_latest_written() {
        let mut list = vec![s("a", State::Working, 100), s("b", State::Idle, 100), s("a", State::Done, 200), s("a", State::Idle, 50)];
        arrange(&mut list, 300);
        assert_eq!(list.len(), 2);
        let a = list.iter().find(|x| x.id == "a").unwrap();
        assert_eq!((a.state, a.updated_at), (State::Done, 200));
    }

    #[test]
    fn old_news_fades_and_sinks_but_a_waiting_session_never_does() {
        let now = 100_000;
        let old = now - FADE_SECS;
        assert!(s("a", State::Done, old).faded(now));
        assert!(s("a", State::Working, old).faded(now));
        assert!(s("a", State::Idle, old).faded(now));
        assert!(!s("a", State::Done, old + 1).faded(now));
        assert!(!s("a", State::WaitingPermission, old - 5000).faded(now));
        assert!(!s("a", State::WaitingQuestion, old - 5000).faded(now));

        let mut list = vec![
            s("done-faded", State::Done, old - 10),
            s("idle-fresh", State::Idle, now - 60),
            s("working-faded", State::Working, old),
            s("waiting-for-hours", State::WaitingPermission, old - 5000),
        ];
        arrange(&mut list, now);
        assert_eq!(ids(&list), ["waiting-for-hours", "idle-fresh", "working-faded", "done-faded"]);
    }

    #[test]
    fn a_file_nobody_has_written_for_a_day_has_expired() {
        let now = 1_000_000;
        assert!(!expired(now - EXPIRE_SECS + 1, now, 0));
        assert!(expired(now - EXPIRE_SECS, now, 0));
        // a clock set back does not make a file old
        assert!(!expired(now + 500, now, 0));
        assert_eq!(s("a", State::Done, now + 500).age(now), 0);
    }

    #[test]
    fn a_file_from_before_the_sign_in_has_expired() {
        let (now, signed_in) = (1_000_000, 999_000);
        assert!(expired(signed_in - 1, now, signed_in));
        assert!(!expired(signed_in, now, signed_in));
        assert!(!expired(signed_in + 60, now, signed_in));
        // the sign-in time could not be read: only the day counts
        assert!(!expired(signed_in - 1, now, 0));
    }

    #[test]
    fn the_user_hears_when_a_session_starts_to_wait_or_finishes() {
        let detailed = |id: &str, state: State, detail: &str| Session { detail: detail.into(), ..s(id, state, 100) };
        let before = vec![
            s("works", State::Working, 100),
            s("asks", State::Working, 100),
            s("ends", State::Working, 100),
            detailed("still-waits", State::WaitingPermission, "Bash: cargo test"),
            s("still-done", State::Done, 100),
        ];
        let now = vec![
            s("works", State::Working, 200),
            s("asks", State::WaitingQuestion, 200),
            s("ends", State::Done, 200),
            // written again, with nothing new in it
            Session { updated_at: 200, ..detailed("still-waits", State::WaitingPermission, "Bash: cargo test") },
            s("still-done", State::Done, 200),
            s("new-and-idle", State::Idle, 200),
            s("new-and-waiting", State::WaitingPermission, 200),
        ];
        assert_eq!(ids(&alerts(&before, &now)), ["asks", "ends", "new-and-waiting"]);
        assert!(alerts(&now, &now).is_empty());
        // answered, and gone: nothing to say
        assert!(alerts(&now, &[]).is_empty());
    }

    #[test]
    fn the_next_thing_a_session_asks_is_news_again() {
        let asks = |detail: &str| Session { detail: detail.into(), ..s("a", State::WaitingPermission, 100) };
        assert_eq!(alerts(&[asks("Bash: cargo test")], &[asks("Bash: git push")]).len(), 1);
        // from a question to a permission, with the watcher never having seen the work in between
        let question = Session { state: State::WaitingQuestion, ..asks("Which branch?") };
        assert_eq!(alerts(&[question], &[asks("Bash: git push")]).len(), 1);
        let done = |detail: &str| Session { detail: detail.into(), ..s("a", State::Done, 100) };
        assert_eq!(alerts(&[done("First answer.")], &[done("Second answer.")]).len(), 1);
    }

    #[test]
    fn a_wsl_session_s_window_is_the_one_with_its_folder_and_distro() {
        let mine = |title: &str| editor_window(title, "api-server", "wsl:Ubuntu");
        assert!(mine("main.rs - api-server [WSL: Ubuntu] - Visual Studio Code"));
        assert!(mine("● main.rs - api-server [WSL: Ubuntu] - Visual Studio Code"));
        // no file open, another profile, another build of the editor, a title set to the folder alone
        assert!(mine("api-server [WSL: Ubuntu] - Visual Studio Code"));
        assert!(mine("main.rs - api-server [WSL: Ubuntu] - Work - Visual Studio Code - Insiders"));
        assert!(mine("main.rs - api-server [WSL: Ubuntu] - Cursor"));
        assert!(mine("api-server [WSL: Ubuntu]"));
        assert!(mine("MAIN.RS - API-Server [wsl: ubuntu] - Visual Studio Code"));

        // the same folder opened on Windows, or in another distro
        assert!(!mine("main.rs - api-server - Visual Studio Code"));
        assert!(!mine("main.rs - api-server [WSL: Debian] - Visual Studio Code"));
        // another folder that ends or starts the same way
        assert!(!mine("main.rs - old-api-server [WSL: Ubuntu] - Visual Studio Code"));
        assert!(!mine("main.rs - my api-server [WSL: Ubuntu] - Visual Studio Code"));
        // a file or a page that only names it
        assert!(!mine("api-server [WSL: Ubuntu].md - notes [WSL: Ubuntu] - Visual Studio Code"));
        assert!(!mine("api-server - Search"));
        assert!(!mine(""));
    }

    #[test]
    fn a_folder_s_name_may_hold_the_title_s_own_separator() {
        assert!(editor_window("a.txt - notes - 2026 [WSL: Ubuntu] - Visual Studio Code", "notes - 2026", "wsl:Ubuntu"));
        assert!(editor_window("a.txt - notes - 2026 - Visual Studio Code", "notes - 2026", "windows"));
        // "notes" stands between two separators there, and is still not that window's folder
        assert!(!editor_window("a.txt - notes - 2026 [WSL: Ubuntu] - Visual Studio Code", "notes", "wsl:Ubuntu"));
    }

    #[test]
    fn a_session_on_windows_is_found_in_a_window_of_visual_studio_code() {
        let mine = |title: &str| editor_window(title, "web app", "windows");
        assert!(mine("index.ts - web app - Visual Studio Code"));
        assert!(mine("web app - Visual Studio Code"));
        assert!(mine("index.ts - web app - Visual Studio Code [Administrator]"));
        assert!(mine("index.ts - web app - Work - Visual Studio Code - Insiders"));
        // the folder's name in the title of anything else
        assert!(!mine("web app - Google Chrome"));
        assert!(!mine("web app"));
        // its WSL twin, and a file called like the folder
        assert!(!mine("index.ts - web app [WSL: Ubuntu] - Visual Studio Code"));
        assert!(!mine("web app.md - notes - Visual Studio Code"));
        // a source that says nothing is taken as Windows
        assert!(editor_window("index.ts - web app - Visual Studio Code", "web app", ""));
        assert!(editor_window("index.ts - web app - Visual Studio Code", "web app", "wsl:"));
    }

    #[test]
    fn a_session_without_a_project_has_no_window() {
        assert!(!editor_window("main.rs - api-server [WSL: Ubuntu] - Visual Studio Code", "", "wsl:Ubuntu"));
        assert!(!editor_window(" - Visual Studio Code", "", "windows"));
    }

    #[test]
    fn the_switches_are_on_until_their_file_says_otherwise() {
        let on = Switches { sessions: true, popups: true, answers: true };
        assert_eq!(Switches::default(), on);
        assert_eq!(Switches::parse(""), on);
        assert_eq!(Switches::parse("popups = false"), Switches { popups: false, ..on });
        assert_eq!(Switches::parse("answers = false"), Switches { answers: false, ..on });
        assert_eq!(Switches::parse("sessions = false\r\npopups = true\r\n"), Switches { sessions: false, ..on });
        // a key of a later build, a file that is not TOML, a switch that is not one
        assert_eq!(Switches::parse("sessions = false\nsound = true"), Switches { sessions: false, ..on });
        assert_eq!(Switches::parse("sessions = [["), on);
        assert_eq!(Switches::parse("sessions = \"no\""), on);
    }

    #[test]
    fn the_switches_come_back_as_they_were_written() {
        for bits in 0..8u8 {
            let switches = Switches { sessions: bits & 1 != 0, popups: bits & 2 != 0, answers: bits & 4 != 0 };
            assert_eq!(Switches::parse(&switches.to_toml()), switches);
        }
    }
}
