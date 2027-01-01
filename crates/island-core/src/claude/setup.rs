//! Registers the island's hook in Claude Code's settings on Windows, and takes it out again: the text of
//! `settings.json` goes in and comes out changed. `claude-hooks/install.sh` does the same inside WSL.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! The settings belong to the user, so everything that is not the island's keeps its value and its place.

use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Number, Value};

/// The events the hook is registered for, in the order they are added to the settings.
const EVENTS: [&str; 12] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PermissionDenied",
    "Stop",
    "StopFailure",
    "Interrupt",
    "PermissionRequest",
    "SessionEnd",
];

/// The program's file name and its first argument: what marks a handler as the island's.
const PROGRAM: &str = "rustyisland.exe";
/// The word that makes the island's program the hook: `rustyisland.exe claude-hook <folder>`.
pub const VERB: &str = "claude-hook";

/// For how many seconds Claude Code lets an ordinary event's hook run.
const TIMEOUT: u64 = 5;
/// A permission request may be answered by the island, so Claude Code waits as long as the hook does, and a bit more.
const ASK_TIMEOUT: u64 = 3630;

/// Where the hook is and where it writes.
pub struct Hook<'a> {
    pub exe: &'a str,
    pub folder: &'a str,
    /// Whether every Claude Code that reads the settings knows the `Interrupt` event ([`knows_interrupt`]). One that
    /// does not stops at its start with a warning about the entry, so the entry is left out for it; an interrupted
    /// turn then shows as at work until the session's next prompt.
    pub interrupt: bool,
}

/// The oldest Claude Code that was seen to take an entry for `Interrupt`. 2.1.319 was seen to refuse one.
pub const INTERRUPT_SEEN: (u32, u32, u32) = (2, 1, 358);

/// The version at the start of what `claude --version` prints ("2.1.358 (Claude Code)"), or of the rest of a folder's
/// name that carries one ("2.1.358-win32-x64").
pub fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut numbers = text.trim_start().splitn(3, '.').map(|part| {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    });
    Some((numbers.next()??, numbers.next()??, numbers.next()??))
}

/// Whether the `Interrupt` entry can be written where these versions of Claude Code read the settings: each of them
/// has to know the event, and where none was found, nothing is known.
pub fn knows_interrupt(versions: &[(u32, u32, u32)]) -> bool {
    !versions.is_empty() && versions.iter().all(|version| *version >= INTERRUPT_SEEN)
}

/// The events the hook is registered for where `hook` is installed.
fn events(hook: &Hook<'_>) -> impl Iterator<Item = &'static str> {
    EVENTS.into_iter().filter(move |event| hook.interrupt || *event != "Interrupt")
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// The settings already are as they should be: the file is not to be written.
    Same,
    /// The settings' new text.
    To(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("not JSON: {0}")]
    Malformed(String),
    #[error("the settings are not a JSON object")]
    NotAnObject,
    #[error("\"hooks\" in the settings is not what Claude Code writes there")]
    StrangeHooks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Absent,
    Installed,
    Differs,
}

/// With the hook registered for every event it needs, in place of any earlier entry of the island's.
pub fn install(settings: &str, hook: &Hook<'_>) -> Result<Change, Error> {
    let before = read(settings)?;
    // in place already: what others have added around the entries is no reason to rewrite the file
    if standing(&before, hook) == Status::Installed {
        return Ok(Change::Same);
    }
    let mut after = before.clone();
    let emptied = strip(&mut after);
    add(&mut after, hook);
    tidy(&mut after, &emptied);
    Ok(change(before, after))
}

/// Without any entry of the island's.
pub fn remove(settings: &str) -> Result<Change, Error> {
    let before = read(settings)?;
    let mut after = before.clone();
    let emptied = strip(&mut after);
    tidy(&mut after, &emptied);
    Ok(change(before, after))
}

/// Whether the settings hold the hook: as `install` would write it (`Installed`), in another form such as an older
/// path or a missing event (`Differs`), or not at all (`Absent`). Settings that cannot be read count as `Absent`.
/// Where other people's entries stand makes no difference.
pub fn status(settings: &str, hook: &Hook<'_>) -> Status {
    read(settings).map_or(Status::Absent, |root| standing(&root, hook))
}

/// The program the settings name as the island's hook, if they name one in the form `install` writes. The island looks
/// whether that program is still there: when a newer version has replaced it in another folder, the entry is to follow.
pub fn registered(settings: &str) -> Option<String> {
    let root = read(settings).ok()?;
    let Json::Object(events) = get(&root, "hooks")? else { return None };
    for (_, groups) in events {
        let Json::Array(groups) = groups else { continue };
        for group in groups {
            let Json::Object(group) = group else { continue };
            let Some(Json::Array(handlers)) = get(group, "hooks") else { continue };
            for one in handlers.iter().filter(|one| ours(one)) {
                let Json::Object(one) = one else { continue };
                if let (Some(Json::String(command)), Some(_)) = (get(one, "command"), get(one, "args")) {
                    return Some(command.clone());
                }
            }
        }
    }
    None
}

/// [`status`] of settings that have been read.
fn standing(root: &[(String, Json)], hook: &Hook<'_>) -> Status {
    let Some(Json::Object(events)) = get(root, "hooks") else { return Status::Absent };
    let (mut found, mut as_written) = (Vec::new(), true);
    for (event, groups) in events {
        let Json::Array(groups) = groups else { continue };
        for group in groups {
            let Json::Object(group) = group else { continue };
            let Some(Json::Array(handlers)) = get(group, "hooks") else { continue };
            for one in handlers.iter().filter(|one| ours(one)) {
                found.push(event.as_str());
                // alone in a group without a matcher, and word for word what would be written
                as_written &= group.len() == 1 && handlers.len() == 1 && one.value() == handler(event, hook).value();
            }
        }
    }
    if found.is_empty() {
        return Status::Absent;
    }
    let once_each = found.len() == self::events(hook).count() && self::events(hook).all(|event| found.contains(&event));
    if as_written && once_each { Status::Installed } else { Status::Differs }
}

/// A JSON object's members, in the document's order.
type Members = Vec<(String, Json)>;

/// A JSON value that remembers the order of every object's keys, which `serde_json`'s own map does not.
#[derive(Clone, Debug)]
enum Json {
    Object(Members),
    Array(Vec<Json>),
    String(String),
    Number(Number),
    Bool(bool),
    Null,
}

impl Json {
    /// The same value without the order, to compare two documents by what they say.
    fn value(&self) -> Value {
        match self {
            Json::Object(members) => Value::Object(members.iter().map(|(k, v)| (k.clone(), v.value())).collect()),
            Json::Array(items) => Value::Array(items.iter().map(Json::value).collect()),
            Json::String(text) => Value::String(text.clone()),
            Json::Number(number) => Value::Number(number.clone()),
            Json::Bool(yes) => Value::Bool(*yes),
            Json::Null => Value::Null,
        }
    }

    /// Appends the value to `out`, laid out as `jq .` and Claude Code do it, `depth` levels in.
    fn print(&self, out: &mut String, depth: usize) {
        match self {
            Json::Object(members) => {
                print_list(out, depth, ['{', '}'], members, |out, (key, value)| {
                    print_string(out, key);
                    out.push_str(": ");
                    value.print(out, depth + 1);
                });
            }
            Json::Array(items) => print_list(out, depth, ['[', ']'], items, |out, item| item.print(out, depth + 1)),
            Json::String(text) => print_string(out, text),
            Json::Number(number) => out.push_str(&number.to_string()),
            Json::Bool(yes) => out.push_str(if *yes { "true" } else { "false" }),
            Json::Null => out.push_str("null"),
        }
    }
}

/// An object or an array: one element on each line, or the bare brackets when there is none.
fn print_list<T>(out: &mut String, depth: usize, [open, close]: [char; 2], items: &[T], one: impl Fn(&mut String, &T)) {
    out.push(open);
    for (index, item) in items.iter().enumerate() {
        out.push_str(if index == 0 { "\n" } else { ",\n" });
        out.push_str(&"  ".repeat(depth + 1));
        one(out, item);
    }
    if !items.is_empty() {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push(close);
}

fn print_string(out: &mut String, text: &str) {
    out.push_str(&serde_json::to_string(text).expect("a string can always be written as JSON"));
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Json, D::Error> {
        deserializer.deserialize_any(Reader)
    }
}

struct Reader;

impl<'de> Visitor<'de> for Reader {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, yes: bool) -> Result<Json, E> {
        Ok(Json::Bool(yes))
    }

    fn visit_i64<E>(self, number: i64) -> Result<Json, E> {
        Ok(Json::Number(number.into()))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Json, E> {
        Ok(Json::Number(number.into()))
    }

    fn visit_f64<E>(self, number: f64) -> Result<Json, E> {
        Ok(Number::from_f64(number).map_or(Json::Null, Json::Number))
    }

    fn visit_str<E>(self, text: &str) -> Result<Json, E> {
        Ok(Json::String(text.to_owned()))
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut members = Members::new();
        while let Some((key, value)) = map.next_entry::<String, Json>()? {
            // a repeated key keeps its first place and its last value, as other JSON readers have it
            *member(&mut members, &key, Json::Null) = value;
        }
        Ok(Json::Object(members))
    }
}

fn get<'a>(members: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    members.iter().find(|(name, _)| name == key).map(|(_, value)| value)
}

fn get_mut<'a>(members: &'a mut [(String, Json)], key: &str) -> Option<&'a mut Json> {
    members.iter_mut().find(|(name, _)| name == key).map(|(_, value)| value)
}

/// The value under `key`, which is first added at the end, as `missing`, when it is not there.
fn member<'a>(members: &'a mut Members, key: &str, missing: Json) -> &'a mut Json {
    let index = members.iter().position(|(name, _)| name == key).unwrap_or_else(|| {
        members.push((key.to_owned(), missing));
        members.len() - 1
    });
    &mut members[index].1
}

/// The settings' members. Their `hooks`, if any, are known to be an object of arrays afterwards.
fn read(settings: &str) -> Result<Members, Error> {
    let text = settings.strip_prefix('\u{feff}').unwrap_or(settings);
    if text.trim().is_empty() {
        return Ok(Members::new());
    }
    let json: Json = serde_json::from_str(text).map_err(|error| Error::Malformed(error.to_string()))?;
    let Json::Object(root) = json else { return Err(Error::NotAnObject) };
    let usual = match get(&root, "hooks") {
        None => true,
        Some(Json::Object(events)) => events.iter().all(|(_, groups)| matches!(groups, Json::Array(_))),
        Some(_) => false,
    };
    if usual { Ok(root) } else { Err(Error::StrangeHooks) }
}

/// Whether a handler is the island's, whatever folder or path it names.
fn ours(handler: &Json) -> bool {
    let Json::Object(handler) = handler else { return false };
    let Some(Json::String(command)) = get(handler, "command") else { return false };
    match get(handler, "args") {
        Some(Json::Array(args)) => {
            let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
            name.eq_ignore_ascii_case(PROGRAM) && matches!(args.first(), Some(Json::String(first)) if first == VERB)
        }
        Some(_) => false,
        // written by hand as one line for a shell; WSL's script is another install, wherever it was put
        None => {
            let command = command.to_ascii_lowercase();
            command.contains("rustyisland") && command.contains(VERB) && !command.contains("rustyisland-state.sh")
        }
    }
}

/// Takes the island's handlers out, and with them every matcher group that held nothing else. The events this leaves
/// empty are named and not yet removed, so that an entry added again finds its event where it was: see [`tidy`].
fn strip(root: &mut Members) -> Vec<String> {
    let mut emptied = Vec::new();
    let Some(Json::Object(events)) = get_mut(root, "hooks") else { return emptied };
    for (event, groups) in events {
        let Json::Array(groups) = groups else { continue };
        let mut took = false;
        groups.retain_mut(|group| {
            let Json::Object(group) = group else { return true };
            let Some(Json::Array(handlers)) = get_mut(group, "hooks") else { return true };
            let count = handlers.len();
            handlers.retain(|handler| !ours(handler));
            let lost = handlers.len() < count;
            took |= lost;
            !(lost && handlers.is_empty())
        });
        if took && groups.is_empty() {
            emptied.push(event.clone());
        }
    }
    emptied
}

/// Removes the events [`strip`] emptied and nothing filled again, and `hooks` itself if that leaves nothing in it.
fn tidy(root: &mut Members, emptied: &[String]) {
    if emptied.is_empty() {
        return;
    }
    let Some(Json::Object(events)) = get_mut(root, "hooks") else { return };
    events.retain(|(event, groups)| !(emptied.contains(event) && matches!(groups, Json::Array(g) if g.is_empty())));
    if events.is_empty() {
        root.retain(|(key, _)| key != "hooks");
    }
}

/// Appends one matcher group with the island's handler to each event.
fn add(root: &mut Members, hook: &Hook<'_>) {
    let Json::Object(events) = member(root, "hooks", Json::Object(Members::new())) else { return };
    for event in self::events(hook) {
        if let Json::Array(groups) = member(events, event, Json::Array(Vec::new())) {
            let group = vec![("hooks".to_owned(), Json::Array(vec![handler(event, hook)]))];
            groups.push(Json::Object(group));
        }
    }
}

/// The island's handler for one event, in exec form: with `args`, so that no shell reads the paths.
fn handler(event: &str, hook: &Hook<'_>) -> Json {
    let text = |value: &str| Json::String(value.to_owned());
    let timeout = if event == "PermissionRequest" { ASK_TIMEOUT } else { TIMEOUT };
    let mut members = vec![
        ("type".to_owned(), text("command")),
        ("command".to_owned(), text(hook.exe)),
        ("args".to_owned(), Json::Array(vec![text(VERB), text(hook.folder)])),
        ("timeout".to_owned(), Json::Number(timeout.into())),
    ];
    // a permission request's answer is waited for, and a session that is ending would not wait for the background
    if !matches!(event, "PermissionRequest" | "SessionEnd") {
        members.push(("async".to_owned(), Json::Bool(true)));
    }
    Json::Object(members)
}

/// The new text, unless the settings say what they said before.
fn change(before: Members, after: Members) -> Change {
    let after = Json::Object(after);
    if Json::Object(before).value() == after.value() {
        return Change::Same;
    }
    let mut text = String::new();
    after.print(&mut text, 0);
    text.push('\n');
    Change::To(text)
}

/// The lines that end the two scripts inside [`wsl_script`]. No line of either script may be one of them.
const HOOK_ENDS: &str = "RUSTYISLAND_HOOK_ENDS";
const INSTALLER_ENDS: &str = "RUSTYISLAND_INSTALLER_ENDS";

/// A script for `sh` inside WSL that installs the hook there. It unpacks the hook and its installer, which the
/// island's program carries with it, into a folder of its own, runs the installer for `folder`, the island's folder of
/// session files as Windows names it, and takes its folder away again. None where it cannot be written down safely: a
/// script with a line that would end it early, a folder whose name has a line break.
pub fn wsl_script(hook: &str, installer: &str, folder: &str) -> Option<String> {
    let lines = |text: &str| {
        let mut text = text.replace("\r\n", "\n");
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text
    };
    let (hook, installer) = (lines(hook), lines(installer));
    if hook.lines().any(|line| line == HOOK_ENDS) || installer.lines().any(|line| line == INSTALLER_ENDS) || folder.contains(['\n', '\r']) {
        return None;
    }
    // inside single quotes a shell takes everything as it stands, but for the quote itself
    let folder = folder.replace('\'', r"'\''");
    Some(format!(
        "set -eu\n\
         d=$(mktemp -d)\n\
         trap 'rm -rf \"$d\"' EXIT\n\
         cat >\"$d/state.sh\" <<'{HOOK_ENDS}'\n\
         {hook}{HOOK_ENDS}\n\
         cat >\"$d/install.sh\" <<'{INSTALLER_ENDS}'\n\
         {installer}{INSTALLER_ENDS}\n\
         sh \"$d/install.sh\" --dir '{folder}'\n"
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const EXE: &str = r"C:\Program Files\rustyisland\rustyisland.exe";
    const FOLDER: &str = r"C:\Users\u\AppData\Roaming\rustyisland\claude";
    const HOOK: Hook<'static> = Hook { exe: EXE, folder: FOLDER, interrupt: true };

    fn changed(result: Result<Change, Error>) -> String {
        match result {
            Ok(Change::To(text)) => text,
            other => panic!("expected new settings, got {other:?}"),
        }
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn keys(text: &str, path: &[&str]) -> Vec<String> {
        let mut json: Json = serde_json::from_str(text).unwrap();
        for key in path {
            let Json::Object(mut members) = json else { panic!("not an object") };
            json = get_mut(&mut members, key).unwrap().clone();
        }
        let Json::Object(members) = json else { panic!("not an object") };
        members.into_iter().map(|(key, _)| key).collect()
    }

    /// Every handler of the island's in the settings, with its event.
    fn our_handlers(text: &str) -> Vec<(String, Value)> {
        let mut found = Vec::new();
        for (event, groups) in parsed(text)["hooks"].as_object().unwrap() {
            for group in groups.as_array().unwrap() {
                for handler in group["hooks"].as_array().into_iter().flatten() {
                    if ours(&serde_json::from_str(&handler.to_string()).unwrap()) {
                        found.push((event.clone(), handler.clone()));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn an_older_claude_code_gets_no_entry_for_the_event_it_does_not_know() {
        let older = Hook { interrupt: false, ..HOOK };
        let text = changed(install(r#"{"theme":"dark"}"#, &older));
        assert_installed(&text, &older);
        assert_eq!(our_handlers(&text).len(), 11);
        assert!(parsed(&text)["hooks"].get("Interrupt").is_none());
        assert_eq!(status(&text, &older), Status::Installed);
        assert_eq!(install(&text, &older), Ok(Change::Same));
        // the same settings are not as they should be once every Claude Code knows the event, and the other way round
        assert_eq!(status(&text, &HOOK), Status::Differs);
        let newer = changed(install(&text, &HOOK));
        assert_installed(&newer, &HOOK);
        assert_eq!(status(&newer, &older), Status::Differs);
        // back to an older one: the entry goes, and another program's hook on that event stays
        let mut shared = parsed(&newer);
        shared["hooks"]["Interrupt"].as_array_mut().unwrap().insert(0, json!({"hooks": [{"type": "command", "command": "other.exe"}]}));
        let back = changed(install(&shared.to_string(), &older));
        assert_installed(&back, &older);
        assert_eq!(parsed(&back)["hooks"]["Interrupt"], json!([{"hooks": [{"type": "command", "command": "other.exe"}]}]));
    }

    #[test]
    fn a_version_is_read_from_what_claude_prints_and_from_a_folder_s_name() {
        assert_eq!(version("2.1.358 (Claude Code)"), Some((2, 1, 358)));
        assert_eq!(version("  2.1.319\r\n"), Some((2, 1, 319)));
        assert_eq!(version("2.1.358-win32-x64"), Some((2, 1, 358)));
        assert_eq!(version("10.0.1"), Some((10, 0, 1)));
        for text in ["", "claude", "2.1", "2.x.3", "v2.1.358", "2..5", "-1.2.3"] {
            assert_eq!(version(text), None, "{text}");
        }
        assert!(knows_interrupt(&[(2, 1, 358)]) && knows_interrupt(&[(2, 1, 400), (2, 2, 0), (3, 0, 1)]));
        assert!(!knows_interrupt(&[(2, 1, 357)]) && !knows_interrupt(&[(2, 1, 358), (2, 1, 319)]) && !knows_interrupt(&[(1, 9, 999)]));
        // where no Claude Code was found, nothing is known of what it takes
        assert!(!knows_interrupt(&[]));
    }

    #[test]
    fn the_program_the_settings_name_can_be_asked_for() {
        assert_eq!(registered(""), None);
        assert_eq!(registered("{"), None);
        assert_eq!(registered(r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"other.exe","args":["x"]}]}]}}"#), None);
        let installed = changed(install(r#"{"theme":"dark"}"#, &HOOK));
        assert_eq!(registered(&installed).as_deref(), Some(EXE));
        // one written by hand for a shell names no program that could be looked for
        let by_hand = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"C:/x/rustyisland.exe claude-hook C:/y"}]}]}}"#;
        assert_eq!(registered(by_hand), None);
        assert_eq!(registered(&changed(remove(&installed))), None);
    }

    fn assert_installed(text: &str, hook: &Hook<'_>) {
        let found = our_handlers(text);
        assert_eq!(found.len(), events(hook).count());
        for event in events(hook) {
            let mut expected = json!({"type": "command", "command": hook.exe, "args": ["claude-hook", hook.folder]});
            expected["timeout"] = json!(if event == "PermissionRequest" { 3630 } else { 5 });
            if event != "PermissionRequest" && event != "SessionEnd" {
                expected["async"] = json!(true);
            }
            let of_event: Vec<_> = found.iter().filter(|(name, _)| name == event).collect();
            assert_eq!(of_event.len(), 1, "{event}");
            assert_eq!(of_event[0].1, expected, "{event}");
        }
    }

    #[test]
    fn installing_into_no_file_or_an_empty_object_adds_the_twelve_events_in_order() {
        for settings in ["", "  \r\n\t", "{}", "\u{feff}{}", "\u{feff}"] {
            let text = changed(install(settings, &HOOK));
            assert_installed(&text, &HOOK);
            assert_eq!(keys(&text, &["hooks"]), EVENTS);
            assert!(text.starts_with('{') && text.ends_with("}\n"));
            for event in EVENTS {
                let groups = &parsed(&text)["hooks"][event];
                assert_eq!(groups.as_array().unwrap().len(), 1);
                assert!(groups[0].get("matcher").is_none());
            }
        }
    }

    #[test]
    fn other_settings_keep_their_values_and_their_order() {
        let settings = r#"{"theme": "dark", "env": {"Z": "1", "A": "2"}, "hooks": {"Stop": [], "Notification": []},
            "permissions": {"deny": [], "allow": ["b", "a"]}, "model": "x"}"#;
        let text = changed(install(settings, &HOOK));
        assert_eq!(keys(&text, &[]), ["theme", "env", "hooks", "permissions", "model"]);
        assert_eq!(keys(&text, &["env"]), ["Z", "A"]);
        assert_eq!(keys(&text, &["permissions"]), ["deny", "allow"]);
        assert_eq!(keys(&text, &["hooks"])[..3], ["Stop", "Notification", "SessionStart"]);
        let (old, new) = (parsed(settings), parsed(&text));
        for key in ["theme", "env", "permissions", "model"] {
            assert_eq!(new[key], old[key]);
        }
        assert_eq!(new["hooks"]["Notification"], json!([]));

        let without = changed(install(r#"{"z": 1, "a": 2}"#, &HOOK));
        assert_eq!(keys(&without, &[]), ["z", "a", "hooks"]);
    }

    #[test]
    fn other_hooks_stay_where_they_are_and_ours_come_after_them() {
        let settings = r#"{"hooks": {
            "Stop": [{"hooks": [{"type": "command", "command": "notify-send done"}]}],
            "PreToolUse": [{"matcher": "Bash", "hooks": [{"command": "my-guard", "type": "command"}]}]}}"#;
        let text = changed(install(settings, &HOOK));
        assert_installed(&text, &HOOK);
        let (old, new) = (parsed(settings), parsed(&text));
        for event in ["Stop", "PreToolUse"] {
            assert_eq!(new["hooks"][event].as_array().unwrap().len(), 2);
            assert_eq!(new["hooks"][event][0], old["hooks"][event][0]);
        }
    }

    #[test]
    fn an_earlier_entry_of_ours_is_replaced_not_doubled() {
        let earlier = [
            json!({"type": "command", "command": r"D:\old\rustyisland.exe", "args": ["claude-hook", r"D:\old\claude"]}),
            json!({"type": "command", "command": r"C:\x\RustyIsland.EXE", "args": ["claude-hook", "f"]}),
            json!({"type": "command", "command": "C:/x/rustyisland.exe", "args": ["claude-hook"]}),
            json!({"type": "command", "command": "rustyisland.exe", "args": ["claude-hook", "f"]}),
            json!({"type": "command", "command": r#""C:\x\rustyisland.exe" claude-hook "f""#}),
            json!({"type": "command", "command": r"C:\x\RustyIsland.exe CLAUDE-HOOK f"}),
        ];
        for handler in earlier {
            let settings = json!({"hooks": {"Stop": [{"hooks": [handler]}], "Notification": [{"hooks": [handler]}]}});
            let text = changed(install(&settings.to_string(), &HOOK));
            assert_installed(&text, &HOOK);
            assert_eq!(parsed(&text)["hooks"]["Stop"].as_array().unwrap().len(), 1);
            assert!(parsed(&text)["hooks"].get("Notification").is_none());
        }
    }

    #[test]
    fn handlers_that_only_resemble_ours_are_left_alone() {
        let others = json!([
            {"type": "command", "command": "'/home/u/.claude/hooks/rustyisland-state.sh' '/mnt/c/claude'"},
            {"type": "command", "command": "'/src/rustyisland/claude-hooks/rustyisland-state.sh' '/x'"},
            {"type": "command", "command": "'/src/claude-hook/RustyIsland-State.sh' '/x'"},
            {"type": "command", "command": r"C:\x\rustyisland.exe", "args": ["something-else"]},
            {"type": "command", "command": r"C:\x\other.exe", "args": ["claude-hook", "f"]},
            {"type": "command", "command": r"C:\x\not-rustyisland.exe", "args": ["claude-hook", "f"]},
            {"type": "command", "command": "rustyisland claude-hook", "args": []},
        ]);
        let settings = json!({"hooks": {"Stop": [{"hooks": others}]}}).to_string();
        assert_eq!(remove(&settings), Ok(Change::Same));
        assert_eq!(status(&settings, &HOOK), Status::Absent);
        let text = changed(install(&settings, &HOOK));
        assert_eq!(parsed(&text)["hooks"]["Stop"][0]["hooks"], others);
        assert_installed(&text, &HOOK);
    }

    #[test]
    fn installing_twice_changes_nothing_the_second_time() {
        let settings = r#"{"model": "x", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "beep"}]}]}}"#;
        let text = changed(install(settings, &HOOK));
        assert_eq!(install(&text, &HOOK), Ok(Change::Same));
    }

    #[test]
    fn a_new_path_leaves_the_keys_in_their_places() {
        let old = Hook { exe: r"D:\old\rustyisland.exe", folder: "f", interrupt: true };
        let text = changed(install(r#"{"a": 1}"#, &old));
        let text = text.replacen("\"a\": 1,", "", 1).replace("\n}\n", ",\n  \"z\": 2\n}\n");
        let moved = changed(install(&text, &HOOK));
        assert_eq!(keys(&moved, &[]), ["hooks", "z"]);
        assert_eq!(keys(&moved, &["hooks"]), EVENTS);
        assert_installed(&moved, &HOOK);
    }

    #[test]
    fn removing_after_installing_gives_the_settings_back() {
        let originals = [
            "{}",
            r#"{"model": "x"}"#,
            r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "beep"}]}]}, "model": "x"}"#,
            r#"{"hooks": {"Notification": [], "Odd": [1, {"hooks": 2}, {"hooks": []}, {"matcher": "m"}]}}"#,
        ];
        for original in originals {
            let installed = changed(install(original, &HOOK));
            let removed = changed(remove(&installed));
            assert_eq!(parsed(&removed), parsed(original), "{original}");
        }
    }

    #[test]
    fn an_empty_hooks_object_stays_when_nothing_of_ours_was_there() {
        assert_eq!(remove(r#"{"model": "x", "hooks": {}}"#), Ok(Change::Same));
        assert_eq!(remove(r#"{"model": "x"}"#), Ok(Change::Same));
        assert_eq!(remove(""), Ok(Change::Same));
        // once ours is in it, an empty object and no object at all install to the same text: it goes with ours
        let installed = changed(install(r#"{"hooks": {}}"#, &HOOK));
        assert_eq!(installed, changed(install("{}", &HOOK)));
        assert_eq!(changed(remove(&installed)), "{}\n");
    }

    #[test]
    fn a_group_shared_with_another_handler_keeps_the_other() {
        let settings = json!({"hooks": {"Stop": [{"matcher": "m", "hooks": [
            {"type": "command", "command": "beep"},
            {"type": "command", "command": EXE, "args": ["claude-hook", FOLDER]},
        ]}]}});
        let text = changed(remove(&settings.to_string()));
        let expected =
            json!({"hooks": {"Stop": [{"matcher": "m", "hooks": [{"type": "command", "command": "beep"}]}]}});
        assert_eq!(parsed(&text), expected);
    }

    #[test]
    fn settings_that_cannot_be_understood_are_refused() {
        for settings in ["{", "// mine\n{}", "{} {}", r#"{"a": 1,}"#] {
            assert!(matches!(install(settings, &HOOK), Err(Error::Malformed(_))), "{settings}");
            assert!(matches!(remove(settings), Err(Error::Malformed(_))), "{settings}");
        }
        for settings in ["[]", "1", "\"x\"", "null"] {
            assert_eq!(install(settings, &HOOK), Err(Error::NotAnObject), "{settings}");
        }
        for settings in [r#"{"hooks": []}"#, r#"{"hooks": null}"#, r#"{"hooks": {"Stop": [], "Other": {}}}"#] {
            assert_eq!(install(settings, &HOOK), Err(Error::StrangeHooks), "{settings}");
            assert_eq!(remove(settings), Err(Error::StrangeHooks), "{settings}");
        }
    }

    #[test]
    fn the_status_says_whether_the_hook_is_there_and_current() {
        let installed = changed(install("{}", &HOOK));
        assert_eq!(status(&installed, &HOOK), Status::Installed);
        assert_eq!(status(&installed, &Hook { exe: r"D:\rustyisland.exe", folder: FOLDER, interrupt: true }), Status::Differs);
        assert_eq!(status(&installed, &Hook { exe: EXE, folder: "elsewhere", interrupt: true }), Status::Differs);
        let mut missing = parsed(&installed);
        missing["hooks"].as_object_mut().unwrap().remove("Stop");
        assert_eq!(status(&missing.to_string(), &HOOK), Status::Differs);
        for settings in ["", "{}", r#"{"hooks": {}}"#, "{", "[]", r#"{"hooks": 1}"#] {
            assert_eq!(status(settings, &HOOK), Status::Absent, "{settings}");
        }
    }

    #[test]
    fn other_peoples_entries_before_and_after_ours_do_not_matter() {
        let mut settings = parsed(&changed(install("{}", &HOOK)));
        for event in ["Stop", "PreToolUse", "SessionEnd"] {
            let groups = settings["hooks"][event].as_array_mut().unwrap();
            groups.insert(0, json!({"hooks": [{"type": "command", "command": "first"}]}));
            groups.push(json!({"matcher": "Bash", "hooks": [{"type": "command", "command": "last"}]}));
        }
        settings["hooks"]["Notification"] = json!([{"hooks": [{"type": "command", "command": "beep"}]}]);
        let settings = settings.to_string();
        assert_eq!(status(&settings, &HOOK), Status::Installed);
        assert_eq!(install(&settings, &HOOK), Ok(Change::Same));
    }

    #[test]
    fn entries_of_ours_out_of_order_differ_until_installed_again() {
        let installed = parsed(&changed(install("{}", &HOOK)));
        let ours_on_stop = installed["hooks"]["Stop"][0].clone();
        let handler = ours_on_stop["hooks"][0].clone();
        let beep = json!({"type": "command", "command": "beep"});
        let typed = json!({"type": "command", "command": "rustyisland.exe claude-hook f"});
        let breaks: [&dyn Fn(&mut Value); 9] = [
            &|hooks| hooks["Stop"].as_array_mut().unwrap().push(ours_on_stop.clone()),
            &|hooks| drop(hooks.as_object_mut().unwrap().remove("Stop")),
            &|hooks| hooks["Notification"] = json!([ours_on_stop]),
            &|hooks| hooks["Stop"][0]["hooks"][0]["timeout"] = json!(6),
            &|hooks| drop(hooks["Stop"][0]["hooks"][0].as_object_mut().unwrap().remove("async")),
            &|hooks| hooks["SessionEnd"][0]["hooks"][0]["async"] = json!(true),
            &|hooks| hooks["Stop"][0]["matcher"] = json!("*"),
            &|hooks| hooks["Stop"][0]["hooks"] = json!([handler, beep]),
            &|hooks| hooks["Notification"] = json!([{"hooks": [typed]}]),
        ];
        for (number, spoil) in breaks.iter().enumerate() {
            let mut settings = installed.clone();
            spoil(&mut settings["hooks"]);
            let settings = settings.to_string();
            assert_eq!(status(&settings, &HOOK), Status::Differs, "{number}");
            let again = changed(install(&settings, &HOOK));
            assert_eq!(status(&again, &HOOK), Status::Installed, "{number}");
            assert_installed(&again, &HOOK);
        }
    }

    #[test]
    fn odd_paths_are_kept_exactly() {
        let hook = Hook { exe: r"C:\Users\Zoë Q\App Data\rustyisland.exe", folder: "C:\\it's \"here\"\\クロード", interrupt: true };
        let text = changed(install("{}", &hook));
        assert_installed(&text, &hook);
        assert_eq!(parsed(&text)["hooks"]["Stop"][0]["hooks"][0]["command"], hook.exe);
        assert_eq!(status(&text, &hook), Status::Installed);
    }

    #[test]
    fn deep_values_and_numbers_come_back_equal() {
        let settings = r#"{"deep": [[[{"a": {"b": [null, true, false, {}, []]}}]]],
            "numbers": [1, -2, 3.5, 1e3, 0, 18446744073709551615, -9223372036854775808],
            "text": "a\n\t\u0001é\ud83d\ude00"}"#;
        let text = changed(install(settings, &HOOK));
        for key in ["deep", "numbers", "text"] {
            assert_eq!(parsed(&text)[key], parsed(settings)[key], "{key}");
        }
    }

    #[test]
    fn a_repeated_key_keeps_its_last_value() {
        let text = changed(install(r#"{"a": 1, "b": 2, "a": 3}"#, &HOOK));
        assert_eq!(keys(&text, &[]), ["a", "b", "hooks"]);
        assert_eq!(parsed(&text)["a"], 3);
    }

    #[test]
    fn the_text_is_laid_out_as_claude_code_writes_it() {
        let settings = r#"{"z":[1,"a\"b"],"o":{},"l":[],"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":"rustyisland claude-hook x"},{"type":"command","command":"beep"}]}]},"n":null}"#;
        let expected = r#"{
  "z": [
    1,
    "a\"b"
  ],
  "o": {},
  "l": [],
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "beep"
          }
        ]
      }
    ]
  },
  "n": null
}
"#;
        assert_eq!(changed(remove(settings)), expected);
    }

    #[test]
    fn the_script_for_wsl_carries_both_scripts_whole_and_names_the_folder() {
        let hook = "#!/bin/sh\necho \"$1\" 'a' `b`\n";
        let installer = "#!/bin/sh\r\ncp \"$here/state.sh\" \"$hook\"\r\n";
        let script = wsl_script(hook, installer, FOLDER).unwrap();
        assert!(script.starts_with("set -eu\nd=$(mktemp -d)\ntrap 'rm -rf \"$d\"' EXIT\n"), "{script}");
        // each script between its own two lines, as it was written, with the line ends of a shell
        assert!(script.contains("cat >\"$d/state.sh\" <<'RUSTYISLAND_HOOK_ENDS'\n#!/bin/sh\necho \"$1\" 'a' `b`\nRUSTYISLAND_HOOK_ENDS\n"), "{script}");
        assert!(script.contains("<<'RUSTYISLAND_INSTALLER_ENDS'\n#!/bin/sh\ncp \"$here/state.sh\" \"$hook\"\nRUSTYISLAND_INSTALLER_ENDS\n"), "{script}");
        assert!(script.ends_with(&format!("sh \"$d/install.sh\" --dir '{FOLDER}'\n")), "{script}");
        assert!(!script.contains('\r'));
    }

    #[test]
    fn the_fork_s_own_two_scripts_can_be_sent() {
        let hook = include_str!("../../../../claude-hooks/state.sh");
        let installer = include_str!("../../../../claude-hooks/install.sh");
        let script = wsl_script(hook, installer, FOLDER).unwrap();
        assert!(script.len() > hook.len() + installer.len() - 2000, "both are in it");
        if let Some(to) = std::env::var_os("RUSTYISLAND_WSL_SCRIPT_TO") {
            // for a look at the script, and a run of it by hand inside WSL
            std::fs::write(to, script).unwrap();
        }
    }

    #[test]
    fn a_script_without_a_last_line_end_still_ends_before_its_mark() {
        let script = wsl_script("echo hook", "echo installer", FOLDER).unwrap();
        assert!(script.contains("\necho hook\nRUSTYISLAND_HOOK_ENDS\n") && script.contains("\necho installer\nRUSTYISLAND_INSTALLER_ENDS\n"), "{script}");
    }

    #[test]
    fn a_quote_in_the_folder_s_name_cannot_end_its_quotes() {
        let script = wsl_script("a\n", "b\n", r"C:\Users\o'neil\claude; rm -rf ~").unwrap();
        assert!(script.ends_with("--dir 'C:\\Users\\o'\\''neil\\claude; rm -rf ~'\n"), "{script}");
    }

    #[test]
    fn what_cannot_be_written_down_safely_gives_no_script() {
        assert_eq!(wsl_script("a\nRUSTYISLAND_HOOK_ENDS\nb\n", "c\n", FOLDER), None);
        assert_eq!(wsl_script("a\n", "c\nRUSTYISLAND_INSTALLER_ENDS\n", FOLDER), None);
        assert_eq!(wsl_script("a\n", "c\n", "C:\\a\nb"), None);
        // the other script's mark is only a line of text there
        assert!(wsl_script("a\nRUSTYISLAND_INSTALLER_ENDS\n", "c\n", FOLDER).is_some());
    }
}
