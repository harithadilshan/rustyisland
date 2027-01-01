//! Watches the folder in which Claude Code's hooks keep one state file per session, and tells the views which sessions
//! there are and which of them have just come to need the user.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use island_core::claude::hook::Answer;
use island_core::claude::usage::Usage;
use island_core::claude::{self, Session, Switches};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification, FindFirstChangeNotificationW,
    FindNextChangeNotification,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
};
use windows::core::{BOOL, HSTRING};

use super::log::log;
use super::{Event, Tx, unix_now};

/// A session file is a few hundred bytes; what is far larger is something else.
const MAX_FILE: u64 = 64 * 1024;
/// With nothing written the list still changes: a session fades, a dead one's file expires.
const RESCAN: Duration = Duration::from_secs(30);
/// How often the folder is read while Windows does not report its changes.
const POLL: Duration = Duration::from_secs(2);
/// A hook writes a temporary file and renames it: one reading for the two changes.
const SETTLE: Duration = Duration::from_millis(30);
/// A hook's temporary file lives for milliseconds; one this old was left behind by a hook that was killed.
const STALE_TMP_SECS: u64 = 60;
/// Claude Code's own config file is a few hundred kilobytes; what is far larger is not read for two figures.
const MAX_CONFIG: u64 = 16 * 1024 * 1024;
/// The island's own note, in the folder of the session files, that a hook inside WSL is at work for this island.
const WSL_SEEN: &str = "wsl-seen";

/// The user's answer to a permission request, for the hook that waits for it. False when it could not be written.
pub fn answer(ask: &str, answer: Answer) -> bool {
    let Some(answers) = answers_dir() else { return false };
    // The id comes out of a session's file; `island_core::claude::parse` lets through only what can name a file.
    // Renamed into place, as a hook does it: the hook that waits never reads half an answer.
    let (tmp, path) = (answers.join(format!("{ask}.tmp")), answers.join(format!("{ask}.json")));
    std::fs::write(&tmp, claude::hook::answer_file(ask, answer)).is_ok() && std::fs::rename(&tmp, &path).is_ok()
}

/// Where the hooks write: `claude` in the island's data folder, so it follows a portable copy. A hook writes only while
/// the folder is there and only this program makes it, so without this build nothing is written anywhere.
pub fn dir() -> Option<PathBuf> {
    Some(crate::app::data_dir()?.join("claude"))
}

/// The switches of the Settings tab as they are now: read from their file once, then changed through `set_switches`.
static SWITCHES: Mutex<Option<Switches>> = Mutex::new(None);

/// `claude.toml`, beside the island's `settings.toml`.
fn switches_path() -> Option<PathBuf> {
    Some(crate::app::data_dir()?.join("claude.toml"))
}

pub fn switches() -> Switches {
    let mut kept = SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
    *kept.get_or_insert_with(|| {
        let text = switches_path().and_then(|path| std::fs::read_to_string(path).ok());
        text.map_or_else(Switches::default, |text| Switches::parse(&text))
    })
}

pub fn set_switches(switches: Switches) {
    *SWITCHES.lock().unwrap_or_else(|e| e.into_inner()) = Some(switches);
    if let Some(path) = switches_path() {
        let _ = std::fs::write(path, switches.to_toml());
    }
    keep_answers(taking_answers());
}

/// Where a hook that waits and the island exchange the answer to a permission request: `answers` in the folder of the
/// session files. It is there exactly while the island takes answers, and a hook offers a request only where it finds
/// the folder: so no hook waits for an island that was told not to answer.
fn answers_dir() -> Option<PathBuf> {
    Some(dir()?.join("answers"))
}

fn taking_answers() -> bool {
    let switches = switches();
    switches.sessions && switches.answers
}

/// Makes the folder for the answers, or takes it away with what is left in it.
fn keep_answers(on: bool) {
    let Some(answers) = answers_dir() else { return };
    if on {
        let _ = std::fs::create_dir_all(&answers);
    } else if answers.is_dir() {
        let _ = std::fs::remove_dir_all(&answers);
    }
}

/// Tells the hook of every request on show that the island has it: a hook waits for the island's answer only then, and
/// gives up after two seconds without this. Also clears away what the requests of another day left behind.
fn acknowledge(sessions: &[Session], now: u64) {
    let Some(answers) = answers_dir() else { return };
    for ask in sessions.iter().filter_map(|s| s.ask.as_ref()) {
        let seen = answers.join(format!("{}.seen", ask.id));
        if !seen.exists() {
            let _ = std::fs::write(&seen, "");
        }
    }
    for entry in std::fs::read_dir(&answers).into_iter().flatten().flatten() {
        let written = entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        if written.is_some_and(|at| now.saturating_sub(at.as_secs()) >= claude::EXPIRE_SECS) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A place Claude Code runs in, as far as connecting it to the island goes: each has its own settings for the hook.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Windows,
    Wsl,
}

/// What is known of the hook in a place.
#[derive(Clone, PartialEq)]
pub enum Link {
    Off,
    /// Being installed right now.
    Busy,
    On,
    /// The installer's own last words.
    Failed(String),
}

/// What this run of the island has done about each place (Windows, WSL), and what the folders say of it otherwise.
static LINKS: Mutex<([Option<Link>; 2], [bool; 2])> = Mutex::new(([None, None], [false, false]));

/// Whether the hook is in place. What this run of the island did counts first. Else what can be seen without
/// starting anything: on Windows, that Claude Code's settings name this program; for WSL, the island's own note that
/// a hook there has been at work.
pub fn link(place: Place) -> Link {
    let links = LINKS.lock().unwrap_or_else(|e| e.into_inner());
    match &links.0[place as usize] {
        Some(link) => link.clone(),
        None if links.1[place as usize] => Link::On,
        None => Link::Off,
    }
}

/// Looks again for [`link`]: at Claude Code's settings on Windows, and at the sessions for one that runs in WSL.
fn look_at_links(dir: &Path, sessions: &[Session]) {
    let windows = super::claude_hook::registered();
    // WSL cannot be looked into without starting it. So the island notes, in a file that outlasts it, that it has seen
    // a session from there: only a hook inside WSL writes one.
    let note = dir.join(WSL_SEEN);
    let mut wsl = note.exists();
    if !wsl && sessions.iter().any(|s| s.source.starts_with("wsl:")) {
        wsl = std::fs::write(&note, "").is_ok();
    }
    LINKS.lock().unwrap_or_else(|e| e.into_inner()).1 = [windows, wsl];
}

/// Installs the hook in a place, on a thread of its own: Claude Code is asked for its version, WSL may have to start.
/// `done` runs when it is over, with [`link`] saying how it went.
pub fn connect(place: Place, done: impl FnOnce() + Send + 'static) {
    let set = move |link: Link| LINKS.lock().unwrap_or_else(|e| e.into_inner()).0[place as usize] = Some(link);
    set(Link::Busy);
    let work = move || {
        let result = match place {
            Place::Windows => super::claude_hook::register(false),
            Place::Wsl => super::claude_hook::register_wsl(),
        };
        log(&format!("claude: connecting {}: {}", if place == Place::Wsl { "WSL" } else { "Windows" }, result.as_deref().unwrap_or_else(|e| e)));
        if place == Place::Wsl && result.is_ok() {
            // installed from here: as good as seen at work
            if let Some(dir) = dir() {
                let _ = std::fs::write(dir.join(WSL_SEEN), "");
            }
        }
        set(result.map_or_else(Link::Failed, |_| Link::On));
        done();
    };
    if std::thread::Builder::new().name("ri-claude-connect".into()).spawn(work).is_err() {
        set(Link::Failed("no thread to do it on".into()));
    }
}

/// How much of the user's plan is used, as the freshest of Claude Code's copies of the figures says.
static USAGE: Mutex<Option<Usage>> = Mutex::new(None);

pub fn usage() -> Option<Usage> {
    *USAGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Claude Code's own config file on Windows. It holds, among much else, its copy of the plan's figures.
fn claude_config() -> Option<PathBuf> {
    match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir).join(".claude.json")),
        None => Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude.json")),
    }
}

/// What the watcher remembers of Claude Code's config file from one reading to the next.
#[derive(Default)]
struct Config {
    written: Option<SystemTime>,
    read: Option<Instant>,
    usage: Option<Usage>,
}

/// Takes the plan's figures anew from where Claude Code leaves them: the small files that a hook outside Windows
/// writes (`usage` in the folder of the session files), and on Windows Claude Code's own config file. That file is
/// large and written every few seconds while a session runs, so it is read only when it has changed, and then not
/// more often than the folder is read with nothing written. Nothing but the figures is taken from it. True when the
/// figures are not what they were.
fn read_usage(dir: &Path, config: &mut Config) -> bool {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(dir.join("usage")).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") && entry.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE) {
            all.extend(std::fs::read_to_string(&path).ok().and_then(|text| claude::usage::parse(&text)));
        }
    }
    if let Some(path) = claude_config() {
        let written = std::fs::metadata(&path).ok().filter(|m| m.len() <= MAX_CONFIG).and_then(|m| m.modified().ok());
        if written != config.written && config.read.is_none_or(|at| at.elapsed() >= RESCAN) {
            config.read = Some(Instant::now());
            match written.map(|_| std::fs::read_to_string(&path)) {
                // not readable right now: as it was, and once more at the next turn
                Some(Err(_)) => {}
                text => {
                    config.written = written;
                    config.usage = text.and_then(Result::ok).and_then(|text| claude::usage::from_config(&text));
                }
            }
        }
        all.extend(config.usage);
    }
    let now = claude::usage::freshest(all);
    let mut kept = USAGE.lock().unwrap_or_else(|e| e.into_inner());
    let changed = *kept != now;
    *kept = now;
    changed
}

pub fn spawn(tx: Tx) {
    let Some(dir) = dir() else { return };
    let _ = std::thread::Builder::new().name("ri-claude".into()).spawn(move || {
        let signed_in = signed_in();
        let mut watch = None;
        let mut started = false;
        let mut shown: Option<Vec<Session>> = None;
        let mut skipped = Vec::new();
        let mut config = Config::default();
        loop {
            // at the start, and again when the folder was deleted under us
            if watch.is_none() {
                let _ = std::fs::create_dir_all(&dir);
                watch = Watch::open(&dir);
            }
            if !started {
                started = true;
                let how = if watch.is_some() { "watching" } else { "not watched by Windows, reading every 2 s:" };
                // the time the ageing rule goes by, for whoever wonders where a session went
                let since = if signed_in > 0 { format!("signed in at {signed_in}") } else { "sign-in time unknown".into() };
                log(&format!("claude: {how} {} ({since})", dir.display()));
                if let Some(said) = super::claude_hook::follow() {
                    log(&format!("claude: the hook's program had moved: {said}"));
                }
            }
            let sessions = scan(&dir, unix_now(), signed_in, &mut skipped);
            let answers = taking_answers();
            keep_answers(answers);
            if answers {
                acknowledge(&sessions, unix_now());
            }
            look_at_links(&dir, &sessions);
            // the views draw the figures with the sessions, so new figures go out as the sessions do
            let figures = switches().sessions && read_usage(&dir, &mut config);
            if shown.as_ref() != Some(&sessions) || figures {
                // what was already there when the island started is not news
                let alerts = shown.as_deref().map(|before| claude::alerts(before, &sessions)).unwrap_or_default();
                log_changes(shown.as_deref().unwrap_or_default(), &sessions);
                shown = Some(sessions.clone());
                if !tx.send(Event::Claude { sessions, alerts }) {
                    return;
                }
            }
            match &watch {
                Some(w) => {
                    if !w.wait(RESCAN) {
                        watch = None;
                    }
                }
                None => std::thread::sleep(POLL),
            }
        }
    });
}

/// Reads every session file, and clears away what nothing will write again: the files of dead sessions and the
/// temporary files of killed hooks. `skipped` remembers the files that could not be read, so each is logged once.
fn scan(dir: &Path, now: u64, signed_in: u64, skipped: &mut Vec<(PathBuf, u64)>) -> Vec<Session> {
    let mut list = Vec::new();
    let mut unread = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let written = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(now, |d| d.as_secs());
        match path.extension().and_then(|e| e.to_str()) {
            Some("json") => {}
            Some("tmp") => {
                if now.saturating_sub(written) >= STALE_TMP_SECS {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            _ => continue,
        }
        if claude::expired(written, now, signed_in) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if meta.len() > MAX_FILE {
            continue;
        }
        // Not readable right now (a program that does not rename is in the middle of writing it): its next change is
        // reported like any other, and it is read then.
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        match claude::parse(&text, written) {
            Ok(session) => list.push(session),
            Err(e) => {
                let file = (path, written);
                if !skipped.contains(&file) {
                    log(&format!("claude: {} skipped: {e}", file.0.file_name().unwrap_or_default().to_string_lossy()));
                }
                unread.push(file);
            }
        }
    }
    *skipped = unread;
    claude::arrange(&mut list, now);
    list
}

/// Takes a session off the list by deleting its file: the session that died without saying so, or one the user has seen
/// enough of. A session that is alive writes its file again with its next change. The watcher tells the views.
pub fn forget(id: &str) {
    let Some(dir) = dir() else { return };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") || !entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE) {
            continue;
        }
        // Found by what the file says, as the list is. The id comes out of a file, so no path is made of it.
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if claude::parse(&text, 0).is_ok_and(|s| s.id == id) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Brings the editor window of a session's project to the front. False when no window is titled that way: the session
/// runs in a terminal, or its editor gives its windows titles of its own.
pub fn focus_editor(project: &str, source: &str) -> bool {
    struct Find<'a> {
        project: &'a str,
        source: &'a str,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let find = unsafe { &mut *(lp.0 as *mut Find<'_>) };
        // a window of its own that is on screen or minimized, not a dialog of one
        let own = unsafe { IsWindowVisible(hwnd).as_bool() && !GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) };
        if own && claude::editor_window(&title(hwnd), find.project, find.source) {
            find.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut find = Find { project, source, found: None };
    // Windows lists them from the front to the back: of two windows on one folder, the one used last.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut find as *mut _ as isize));
    }
    let Some(hwnd) = find.found else { return false };
    unsafe { focus(hwnd) };
    true
}

/// The Claude desktop app as Windows knows it, and what every id of its package begins with.
pub const DESKTOP_APP: &str = "Claude_pzs8sxrjxfjjc!Claude";
pub const DESKTOP_APP_FAMILY: &str = "Claude_";

/// Brings the Claude desktop app to the front, for a session that runs in it, as upstream does for an app that has
/// notified. On a thread of its own: the app may have to be woken from the tray. True: it has been asked to come.
pub fn focus_desktop_app() -> bool {
    std::thread::Builder::new()
        .name("ri-claude-app".into())
        .spawn(|| {
            super::init_com();
            super::appicon::activate_notif_app(DESKTOP_APP, "Claude");
        })
        .is_ok()
}

/// Brings a terminal's window to the front, for a session that runs in one: Windows Terminal's, the one used last.
/// Nothing says which of its tabs the session has. False where no such window is open.
pub fn focus_terminal() -> bool {
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let found = unsafe { &mut *(lp.0 as *mut Option<HWND>) };
        let own = unsafe { IsWindowVisible(hwnd).as_bool() && !GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) };
        let mut class = [0u16; 64];
        let len = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
        if own && String::from_utf16_lossy(&class[..len]) == "CASCADIA_HOSTING_WINDOW_CLASS" {
            *found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut found: Option<HWND> = None;
    // Windows lists them from the front to the back
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    let Some(hwnd) = found else { return false };
    unsafe { focus(hwnd) };
    true
}

fn title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let got = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

/// The steps of upstream's `appicon::focus_hwnd`, which is private to its file. Windows lets a program bring another
/// one's window to the front only while it has the user's input, which a click on the island gives it.
unsafe fn focus(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let own = GetCurrentThreadId();
        let front = GetForegroundWindow();
        let front_thread = if front.0.is_null() { 0 } else { GetWindowThreadProcessId(front, None) };
        let thread = GetWindowThreadProcessId(hwnd, None);
        let joined_front = front_thread != 0 && front_thread != own && AttachThreadInput(own, front_thread, true).as_bool();
        let joined = thread != 0 && thread != own && thread != front_thread && AttachThreadInput(own, thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if joined {
            let _ = AttachThreadInput(own, thread, false);
        }
        if joined_front {
            let _ = AttachThreadInput(own, front_thread, false);
        }
    }
}

/// One line per session that changed its state, came or went. Not what it asks or answers: that stays out of the log.
fn log_changes(before: &[Session], now: &[Session]) {
    let name = |s: &Session| format!("{} ({})", s.project, s.id.chars().take(8).collect::<String>());
    for s in now {
        if !before.iter().any(|b| b.id == s.id && b.state == s.state) {
            log(&format!("claude: {} {:?}", name(s), s.state));
        }
    }
    for b in before {
        if !now.iter().any(|s| s.id == b.id) {
            log(&format!("claude: {} gone", name(b)));
        }
    }
}

/// Windows' own notice that something in a folder changed.
struct Watch(HANDLE);

impl Watch {
    fn open(dir: &Path) -> Option<Watch> {
        let changes = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, changes) }.ok().map(Watch)
    }

    /// Returns when the folder changed or `timeout` has passed. False when the watch is lost (the folder was deleted).
    fn wait(&self, timeout: Duration) -> bool {
        match unsafe { WaitForSingleObject(self.0, timeout.as_millis() as u32) } {
            WAIT_OBJECT_0 => {
                // Armed again before the folder is read: what is written during the reading shows as the next change.
                if unsafe { FindNextChangeNotification(self.0) }.is_err() {
                    return false;
                }
                std::thread::sleep(SETTLE);
                true
            }
            WAIT_TIMEOUT => true,
            _ => false,
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}

/// When the user signed in to Windows, in Unix seconds; 0 when Windows does not say. Every session from before that is
/// dead (signing out ends WSL too), while the time since the boot is no measure: a shutdown with fast startup keeps it.
fn signed_in() -> u64 {
    // By hand: the `windows` crate has these behind a feature that upstream's Cargo.toml does not switch on.
    windows_core::link!("wtsapi32.dll" "system" fn WTSQuerySessionInformationW(server : *mut core::ffi::c_void, session : u32, class : i32, buffer : *mut *mut WtsInfo, bytes : *mut u32) -> windows_core::BOOL);
    windows_core::link!("wtsapi32.dll" "system" fn WTSFreeMemory(memory : *mut core::ffi::c_void));
    /// `WTSINFOW`; the times are in 100 ns since 1601, UTC.
    #[repr(C)]
    struct WtsInfo {
        state: i32,
        session: u32,
        traffic: [u32; 6],
        station: [u16; 32],
        domain: [u16; 17],
        user: [u16; 21],
        connect: i64,
        disconnect: i64,
        last_input: i64,
        logon: i64,
        current: i64,
    }
    const THIS_SERVER: *mut core::ffi::c_void = core::ptr::null_mut();
    const THIS_SESSION: u32 = u32::MAX;
    const WTS_SESSION_INFO: i32 = 24;
    const UNIX_EPOCH_SECS: i64 = 11_644_473_600;

    let mut info: *mut WtsInfo = core::ptr::null_mut();
    let mut bytes = 0u32;
    unsafe {
        if !WTSQuerySessionInformationW(THIS_SERVER, THIS_SESSION, WTS_SESSION_INFO, &mut info, &mut bytes).as_bool() || info.is_null() {
            return 0;
        }
        let logon = if bytes as usize >= size_of::<WtsInfo>() { (*info).logon / 10_000_000 - UNIX_EPOCH_SECS } else { 0 };
        WTSFreeMemory(info.cast());
        // a time that is not in the past is no sign-in time
        if logon > 0 && (logon as u64) <= unix_now() { logon as u64 } else { 0 }
    }
}
