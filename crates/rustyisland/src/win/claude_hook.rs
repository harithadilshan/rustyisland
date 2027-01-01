//! The island's program as Claude Code's hook on Windows. Claude Code starts it for an event, with the event as JSON on
//! stdin; it applies the rules of `island_core::claude::hook` to the session's file and ends, long before the island
//! proper would have opened a window. For a permission request the island may answer, it stays and waits for the answer.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! Whatever goes wrong here ends in silence: a hook that fails or talks would disturb the session it only watches.
//!
//! The program also puts itself into Claude Code's settings as that hook, and takes itself out:
//! `rustyisland.exe claude-install [--remove]`. And it installs the hook for the sessions inside WSL, which is a script
//! that it carries with it.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use island_core::claude::hook::{self, Around, Event, Step};
use island_core::claude::setup::{self, Change, Hook};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, ReleaseMutex, WaitForSingleObject};
use windows::core::HSTRING;

use super::unix_now;

/// The word after the program's name that registers it as the hook; the hook's own word is `setup::VERB`.
const INSTALL: &str = "claude-install";

/// An event can carry what a tool read or printed; beyond this it is not looked at.
const MAX_EVENT: u64 = 64 * 1024 * 1024;
/// How much of a transcript's end is read for the last answer's token counts.
const TAIL: u64 = 128 * 1024;
/// How long the island has to say that it shows a request. Without that nobody could answer it there.
const ACKNOWLEDGED_WITHIN: Duration = Duration::from_secs(2);

/// True when the program was started as the hook, or to register it: that work is done, and the island proper is not
/// to start.
pub fn run() -> bool {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        Some(arg) if arg == setup::VERB => {
            if let Some(folder) = args.next() {
                event(Path::new(&folder));
            }
            true
        }
        Some(arg) if arg == INSTALL => {
            let (Ok(said) | Err(said)) = register(args.next().is_some_and(|arg| arg == "--remove"));
            // A program without a console says it where its output is led to: `... claude-install | Out-Host`.
            let _ = writeln!(std::io::stdout().lock(), "{said}");
            true
        }
        _ => false,
    }
}

/// Claude Code's folder for the Windows user: its settings, and its own files about the running sessions.
fn config_dir() -> Option<PathBuf> {
    match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude")),
    }
}

/// Puts this program into Claude Code's settings as the hook for the sessions that run on Windows, or takes it out
/// again. Other hooks and everything else in the settings stay as they are, and the settings as they were are kept
/// beside the file. Says what was done, or why nothing was.
pub fn register(remove: bool) -> Result<String, String> {
    let mut settings = config_dir().ok_or("Claude Code's folder is not known: nothing changed")?.join("settings.json");
    // a settings file that is a link is changed where it really is
    if let Ok(real) = std::fs::canonicalize(&settings) {
        settings = real;
    }
    let shown = settings.display().to_string();
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
    let before = match std::fs::read_to_string(&settings) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{shown} cannot be read ({e}): nothing changed")),
    };
    // Said with the result: an entry that had to be left out.
    let mut left_out = String::new();
    let change = if remove {
        setup::remove(&before)
    } else {
        let exe = std::env::current_exe().ok().and_then(|path| path.to_str().map(str::to_string));
        let folder = super::claude::dir().and_then(|path| path.to_str().map(str::to_string));
        let (Some(exe), Some(folder)) = (exe, folder) else {
            return Err("the island's own paths are not known: nothing changed".into());
        };
        let versions = claude_versions();
        let interrupt = setup::knows_interrupt(&versions);
        if !interrupt {
            left_out = match versions.iter().min() {
                Some((a, b, c)) => format!("; without the entry for Interrupt, which Claude Code {a}.{b}.{c} on this PC does not know"),
                None => "; without the entry for Interrupt: no Claude Code was found here to tell whether it knows that event".into(),
            };
        }
        setup::install(&before, &Hook { exe: &exe, folder: &folder, interrupt })
    };
    let text = match change.map_err(|e| format!("{shown} left as it is: {e}"))? {
        Change::Same => return Ok(format!("{shown} already was as it should be{left_out}")),
        Change::To(text) => text,
    };
    let kept = settings.with_extension("json.before-rustyisland");
    let new = settings.with_extension("json.rustyisland-new");
    // The copy is of the settings from before the hook: an update, or taking the hook out, does not write over it.
    let first = setup::registered(&before).is_none() || !kept.exists();
    let written = (|| {
        if let Some(folder) = settings.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if settings.exists() && first {
            std::fs::copy(&settings, &kept)?;
        }
        std::fs::write(&new, text)?;
        std::fs::rename(&new, &settings)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new);
        return Err(format!("{shown} could not be written ({e}): left as it is"));
    }
    let as_it_was = if kept.exists() { format!(" (as it was: {})", kept.display().to_string().trim_start_matches(r"\\?\")) } else { String::new() };
    Ok(if remove { format!("the hook is out of {shown}{as_it_was}") } else { format!("the hook is in {shown}{as_it_was}{left_out}") })
}

/// Whether Claude Code's settings on Windows name this very program as the hook.
pub fn registered() -> bool {
    let named = config_dir().and_then(|dir| std::fs::read_to_string(dir.join("settings.json")).ok()).and_then(|text| setup::registered(&text));
    let this = std::env::current_exe().ok();
    match (named, this) {
        (Some(named), Some(this)) => Path::new(&named) == this || named.eq_ignore_ascii_case(&this.to_string_lossy()),
        _ => false,
    }
}

/// Whether this PC has WSL at all: Windows' own program for it is there. Looked up once.
pub fn has_wsl() -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| wsl_exe().is_some_and(|exe| exe.exists()))
}

fn wsl_exe() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("wsl.exe"))
}

/// Installs the hook for the sessions that run inside WSL, in its default distribution: the hook and its installer
/// are unpacked there and the installer is run, for the folder this island reads. That starts WSL if it is not
/// running, and can take a while then. Says what the installer said last, or why there is no hook now.
pub fn register_wsl() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const HOOK: &str = include_str!("../../../../claude-hooks/state.sh");
    const INSTALLER: &str = include_str!("../../../../claude-hooks/install.sh");
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// Starting WSL from nothing takes ten seconds or so; far beyond that it will not come.
    const PATIENCE: Duration = Duration::from_secs(90);

    let folder = super::claude::dir().and_then(|path| path.to_str().map(str::to_string)).ok_or("the island's own folder is not known")?;
    let script = setup::wsl_script(HOOK, INSTALLER, &folder).ok_or("the hook cannot be sent to WSL as it is")?;
    let exe = wsl_exe().filter(|exe| exe.exists()).ok_or("WSL is not on this PC")?;
    // `-e`: the program as it stands, with no shell of the distribution's in between to read the line its own way
    let mut child = Command::new(exe)
        .args(["-e", "sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("WSL could not be started ({e})"))?;
    // Each pipe has a thread of its own: a program that waits to be read while it is being written to would wait for ever.
    let mut stdin = child.stdin.take();
    let fed = std::thread::spawn(move || stdin.take().map(|mut pipe| pipe.write_all(script.as_bytes())));
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let out = read(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                return Err("WSL did not answer".into());
            }
        }
    };
    let _ = fed.join();
    // the script's lines are UTF-8; what WSL itself has to say comes in Windows' two-byte letters
    let text = |bytes: Vec<u8>| {
        if bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).filter(|byte| **byte == 0).count() * 4 > bytes.len() {
            String::from_utf16_lossy(&bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>())
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };
    let last = |text: String| text.lines().map(str::trim).filter(|line| !line.is_empty()).next_back().map(str::to_string);
    let (out, err) = (last(text(out.join().unwrap_or_default())), last(text(err.join().unwrap_or_default())));
    if status.success() {
        Ok(out.unwrap_or_else(|| "the hook is installed".into()))
    } else {
        Err(err.or(out).unwrap_or_else(|| "the installer did not finish".into()))
    }
}

/// The versions of Claude Code on this PC that read the Windows user's settings: the `claude` command, and the copies
/// that each version of the extension for Visual Studio Code and the desktop app carry in a folder named after it.
/// They can differ, and the oldest decides what the settings may hold ([`setup::knows_interrupt`]).
fn claude_versions() -> Vec<(u32, u32, u32)> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    /// No console window for a program started from one that has none.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut found = Vec::new();
    // through `cmd`, which also finds a `claude.cmd` (an install with npm)
    let asked = Command::new("cmd").args(["/d", "/c", "claude --version"]).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output();
    if let Ok(out) = asked {
        found.extend(setup::version(&String::from_utf8_lossy(&out.stdout)));
    }
    let named = |folder: PathBuf, prefix: &str| -> Vec<(u32, u32, u32)> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.filter_map(|entry| setup::version(entry.file_name().to_string_lossy().strip_prefix(prefix)?)).collect()
    };
    if let Some(home) = std::env::var_os("USERPROFILE") {
        found.extend(named(PathBuf::from(home).join(".vscode").join("extensions"), "anthropic.claude-code-"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        for app in std::fs::read_dir(PathBuf::from(local).join("Claude-Data")).into_iter().flatten().flatten() {
            found.extend(named(app.path().join("claude-code"), ""));
        }
    }
    found
}

/// The entry in Claude Code's settings follows the island to another folder (a newer version beside the old one), but
/// only once the program it names is gone: a second copy of the island, started beside the one in use, takes nothing
/// over. Returns what was done, for the log.
pub fn follow() -> Option<String> {
    let text = std::fs::read_to_string(config_dir()?.join("settings.json")).ok()?;
    let named = setup::registered(&text)?;
    if Path::new(&named).exists() {
        return None;
    }
    let (Ok(said) | Err(said)) = register(false);
    Some(said)
}

fn event(folder: &Path) {
    // only where the island has made its folder: without the island nothing is written anywhere
    if !folder.is_dir() {
        return;
    }
    let mut input = Vec::new();
    if std::io::stdin().lock().take(MAX_EVENT).read_to_end(&mut input).is_err() {
        return;
    }
    let Some(event) = std::str::from_utf8(&input).ok().and_then(Event::parse) else { return };
    let Some(session) = event.session().map(str::to_string) else { return };
    let path = folder.join(format!("{session}.json"));
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let (entrypoint, term_program, project_dir) = (env("CLAUDE_CODE_ENTRYPOINT"), env("TERM_PROGRAM"), env("CLAUDE_PROJECT_DIR"));
    let registry_path = registry_path();
    let registry = registry_path.as_deref().and_then(|path| std::fs::read_to_string(path).ok());
    let transcript_tail = event.transcript().and_then(tail);
    let ask_id = random_id();
    let step = {
        // one event of a session at a time: each starts from the file the last one left
        let _lock = Lock::take(&session);
        let file = read(&path);
        let around = Around {
            now: unix_now(),
            file: file.as_ref().map(|(text, written)| (text.as_str(), *written)),
            entrypoint: &entrypoint,
            term_program: &term_program,
            project_dir: &project_dir,
            source: "windows",
            registry: registry.as_deref(),
            transcript_tail: transcript_tail.as_deref(),
            answers: folder.join("answers").is_dir(),
            ask_id: &ask_id,
        };
        let step = hook::step(&event, &around);
        match &step {
            Step::Write(text) | Step::Ask { file: text, .. } => write(&path, text),
            Step::Remove => {
                let _ = std::fs::remove_file(&path);
            }
            Step::Keep => {}
        }
        step
    };
    if let Step::Ask { id, .. } = step {
        wait(folder, &path, &session, &id, registry_path.as_deref());
    }
}

/// Stays until the request `ask` is answered: by the island, whose answer is then printed for Claude Code, or in the
/// session's own window, which only ends the wait. Claude Code shows its own prompt meanwhile and takes whichever
/// answer comes first; it does not end a hook whose answer it no longer needs, so the hook notices by itself.
fn wait(folder: &Path, path: &Path, session: &str, ask: &str, registry: Option<&Path>) {
    let answers = folder.join("answers");
    let (seen, answer) = (answers.join(format!("{ask}.seen")), answers.join(format!("{ask}.json")));
    let rewrite = |change: &dyn Fn(&str) -> Option<String>| {
        let _lock = Lock::take(session);
        if let Some(text) = read(path).and_then(|(file, _)| change(&file)) {
            write(path, &text);
        }
    };
    let started = Instant::now();
    while !seen.exists() {
        if started.elapsed() >= ACKNOWLEDGED_WITHIN {
            // the island is not there: the request stays on show, without the offer to answer it
            rewrite(&|file| hook::without_ask(file, ask));
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let claude = Process::claude();
    // Claude Code's own file turns to "waiting" a moment after the hook has started: only a change away from that
    // says that the request was answered.
    let mut waited = false;
    let mut round = 0u32;
    while started.elapsed() < Duration::from_secs(hook::ASK_WAIT) {
        if let Ok(text) = std::fs::read_to_string(&answer) {
            match hook::read_answer(&text, ask) {
                Some(given) => {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{}", hook::decision(given));
                    let _ = out.flush();
                    rewrite(&|file| hook::settled(file, ask, unix_now(), given == hook::Answer::Allow));
                    break;
                }
                // not an answer to this request: gone, or the next look would find it again
                None => {
                    let _ = std::fs::remove_file(&answer);
                }
            }
        }
        round += 1;
        if round % 3 == 0 {
            // a later event has moved the session on, or its file is gone
            if !read(path).is_some_and(|(file, _)| hook::still_asks(&file, ask)) {
                break;
            }
            let says = registry.and_then(|path| std::fs::read_to_string(path).ok()).and_then(|file| hook::registry_waits(&file, session));
            match says {
                Some(true) => waited = true,
                // answered in the session's own window
                Some(false) if waited => {
                    rewrite(&|file| hook::settled(file, ask, unix_now(), false));
                    break;
                }
                _ => {}
            }
        }
        // until the next look; or until Claude Code is gone, and the session with it
        let pause = if started.elapsed() < Duration::from_secs(120) { 100 } else { 500 };
        match &claude {
            Some(process) if process.ended_within(pause) => break,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(pause as u64)),
        }
    }
    let _ = std::fs::remove_file(&seen);
    let _ = std::fs::remove_file(&answer);
}

/// The session's file and when it was written, in Unix seconds.
fn read(path: &Path) -> Option<(String, u64)> {
    let text = std::fs::read_to_string(path).ok()?;
    let written = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((text, written))
}

/// Written beside the file and renamed into its place: the island never reads half a file.
fn write(path: &Path, text: &str) {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, text).is_err() {
        return;
    }
    if std::fs::rename(&tmp, path).is_err() {
        // the island is reading it this very moment
        std::thread::sleep(Duration::from_millis(50));
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Claude Code's own file about the session this hook runs for. Claude Code names its process to its hooks.
fn registry_path() -> Option<PathBuf> {
    let pid: u32 = std::env::var("CLAUDE_PID").ok()?.parse().ok()?;
    Some(config_dir()?.join("sessions").join(format!("{pid}.json")))
}

fn tail(path: &str) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// An id for a request that no other program could guess: only who can read the session's file can answer it.
/// Empty when Windows gives no random bytes; the request is then not offered to the island.
fn random_id() -> String {
    // By hand: the `windows` crate has its random numbers behind a feature that upstream's Cargo.toml does not switch on.
    windows_core::link!("advapi32.dll" "system" fn SystemFunction036(buffer : *mut u8, len : u32) -> u8);
    let mut bytes = [0u8; 16];
    if unsafe { SystemFunction036(bytes.as_mut_ptr(), bytes.len() as u32) } == 0 {
        return String::new();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One hook at a time for a session: Windows' own lock by name, which is let go even when its holder dies.
struct Lock(HANDLE);

impl Lock {
    /// None when the lock could not be had in a few seconds: the event is then handled without it, which is better
    /// than not at all.
    fn take(session: &str) -> Option<Lock> {
        unsafe {
            let handle = CreateMutexW(None, false, &HSTRING::from(format!("Local\\rustyisland.claude.{session}"))).ok()?;
            let got = WaitForSingleObject(handle, 3000);
            if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
                Some(Lock(handle))
            } else {
                let _ = CloseHandle(handle);
                None
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// The Claude Code process this hook runs for.
struct Process(HANDLE);

impl Process {
    fn claude() -> Option<Process> {
        let pid: u32 = std::env::var("CLAUDE_PID").ok()?.parse().ok()?;
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok().map(Process)
    }

    /// Waits this long, in milliseconds. True when the process has ended.
    fn ended_within(&self, pause: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, pause) == WAIT_OBJECT_0 }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
