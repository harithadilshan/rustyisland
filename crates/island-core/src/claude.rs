//! Claude Code sessions as the island shows them: which are working, which wait for the user, which have finished.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! Each session keeps one small JSON file in a folder of the island's data folder; a hook of Claude Code writes it and
//! the app crate watches the folder. Pure: a file's text and the times are passed in, so the rules are tested on any
//! machine.

use serde::{Deserialize, Serialize};
use thiserror::Error;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub state: State,
    /// The project folder's name: what a row is called.
    pub project: String,
    /// The session's working directory, as the session itself sees it (`/home/me/app` in WSL, `C:\src\app` on Windows).
    pub cwd: String,
    /// One line about the state: the command that waits for permission, the question, the start of the answer.
    pub detail: String,
    /// Where the session runs: `wsl:<distro>` or `windows`.
    pub source: String,
    /// When its file was last written, in Unix seconds.
    pub updated_at: u64,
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
/// add some without a new protocol version.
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
    Ok(Session {
        id,
        state: f.state,
        project,
        cwd,
        detail: one_line(&f.detail, MAX_DETAIL),
        source: one_line(&f.source, MAX_NAME),
        updated_at,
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

impl Session {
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
}

impl Default for Switches {
    fn default() -> Self {
        Switches { sessions: true, popups: true }
    }
}

impl Switches {
    /// From the file's text. Both are on unless the file says otherwise: a switch it leaves out, and every switch of a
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
        }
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
        let on = Switches { sessions: true, popups: true };
        assert_eq!(Switches::default(), on);
        assert_eq!(Switches::parse(""), on);
        assert_eq!(Switches::parse("popups = false"), Switches { sessions: true, popups: false });
        assert_eq!(Switches::parse("sessions = false\r\npopups = true\r\n"), Switches { sessions: false, popups: true });
        // a key of a later build, a file that is not TOML, a switch that is not one
        assert_eq!(Switches::parse("sessions = false\nsound = true"), Switches { sessions: false, popups: true });
        assert_eq!(Switches::parse("sessions = [["), on);
        assert_eq!(Switches::parse("sessions = \"no\""), on);
    }

    #[test]
    fn the_switches_come_back_as_they_were_written() {
        for (sessions, popups) in [(true, true), (true, false), (false, true), (false, false)] {
            let switches = Switches { sessions, popups };
            assert_eq!(Switches::parse(&switches.to_toml()), switches);
        }
    }
}
