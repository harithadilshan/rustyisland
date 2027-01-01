//! What Claude Code's events make of a session's file: the rules of the hook, for the hook that is part of the island's
//! own program and serves Claude Code on Windows. `claude-hooks/state.sh` follows the same rules inside WSL.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! Pure: the event, the session's file as it is and what the hook knows of its surroundings go in, what is to be
//! written comes out. On Windows the hook runs in the background, so two events of a session can arrive the other way
//! round: no rule here takes the order for granted.

use serde_json::{Map, Value};

use super::{MAX_DETAIL, MAX_NAME, MAX_OPTIONS, MAX_TARGET, MAX_TITLE, PROTOCOL, block, folder_name, one_line};

/// For how many seconds a hook waits for the island's answer to a permission request.
pub const ASK_WAIT: u64 = 3600;
/// Long work is written again after this many seconds without news, so that it does not look abandoned.
const REFRESH: u64 = 600;
/// A tool at work is told by the first line of what it works on, this long at most.
const MAX_ACTIVITY: usize = 200;
/// How many started tool calls are remembered, to tell which of them a permission request is about.
const MAX_CALLS: usize = 8;

/// One event of Claude Code, as its hook gets it on stdin.
pub struct Event(Map<String, Value>);

impl Event {
    pub fn parse(text: &str) -> Option<Event> {
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok().map(Event)
    }

    fn text(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or("")
    }

    pub fn name(&self) -> &str {
        self.text("hook_event_name")
    }

    /// The session's id. It becomes a file's name, so one that could not be a plain name is no id.
    pub fn session(&self) -> Option<&str> {
        let id = self.text("session_id");
        let plain = id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        (!id.is_empty() && id.len() <= super::MAX_ID && plain && !id.starts_with('.')).then_some(id)
    }

    /// The session's transcript, for the one event that reads its end: how full the context is once an answer is done.
    pub fn transcript(&self) -> Option<&str> {
        (self.name() == "Stop").then(|| self.text("transcript_path")).filter(|path| !path.is_empty())
    }
}

/// What the hook knows besides the event.
pub struct Around<'a> {
    /// Unix seconds.
    pub now: u64,
    /// The session's file as it is, and when it was written.
    pub file: Option<(&'a str, u64)>,
    /// `CLAUDE_CODE_ENTRYPOINT`, `TERM_PROGRAM` and `CLAUDE_PROJECT_DIR` of the hook's environment.
    pub entrypoint: &'a str,
    pub term_program: &'a str,
    pub project_dir: &'a str,
    /// Where the session runs, as the file is to say it: `windows`.
    pub source: &'a str,
    /// Claude Code's own file about the session, if it keeps one. Not documented: it is used for what it gives and
    /// never needed.
    pub registry: Option<&'a str>,
    /// The end of the transcript (see [`Event::transcript`]).
    pub transcript_tail: Option<&'a str>,
    /// The island takes answers to permission requests.
    pub answers: bool,
    /// An id nobody could guess, for a request the island may answer.
    pub ask_id: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The event changes nothing.
    Keep,
    /// The session's file is to hold this.
    Write(String),
    /// As `Write`, with a permission request the island may answer: the hook now waits for the answer named `id`.
    Ask { file: String, id: String },
    /// The session has ended: its file goes.
    Remove,
}

/// What a tool call works on: a command, a file, an address, a pattern.
fn target_of<'a>(tool: &str, input: Option<&'a Value>) -> &'a str {
    let field = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str).filter(|text| !text.is_empty());
    if tool == "Bash" || tool == "PowerShell" {
        return field("command").unwrap_or("");
    }
    ["file_path", "notebook_path", "url", "query", "pattern", "description", "skill", "plan"].into_iter().find_map(field).unwrap_or("")
}

/// A tool call in one line, "Bash: cargo build": what a waiting request is called, and what it is recognized by.
fn call(tool: &str, target: &str) -> String {
    if target.is_empty() { one_line(tool, MAX_DETAIL) } else { one_line(&format!("{tool}: {target}"), MAX_DETAIL) }
}

/// The first line of a prompt or an answer that says something, without its Markdown.
fn first(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| line.chars().any(char::is_alphanumeric) && !line.trim_start_matches(' ').starts_with('#'))
        .unwrap_or("")
        .trim_start_matches(['>', '*', '`', ' ', '-']);
    one_line(&line.replace("**", "").replace('`', ""), MAX_DETAIL)
}

/// Whether a prompt is one of Claude Code's own and not the user's: the result of a background task and the like come
/// in as prompts too, and begin with a tag in small letters, with or without attributes (`<task-notification>`,
/// `<agent-message from="...">`). What the user pasted or has open in the editor comes in a tag as well, but in one
/// with an underscore (`<pasted_content id="...">`): that is the user's prompt.
fn own_notice(prompt: &str) -> bool {
    let Some(tag) = prompt.trim_start().strip_prefix('<') else { return false };
    let name = tag.bytes().take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-').count();
    let mut rest = &tag[name..];
    while name > 0 {
        let next = rest.trim_start();
        if next.starts_with('>') {
            return true;
        }
        // only a whole attribute, name="value", may stand before the end of the tag
        let key = next.bytes().take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')).count();
        let named = next.len() < rest.len() && next.starts_with(|c: char| c.is_ascii_lowercase());
        match next[key..].strip_prefix("=\"").and_then(|value| value.split_once('"')) {
            Some((_, after)) if named => rest = after,
            _ => return false,
        }
    }
    false
}

/// What a tool at work is told by: the first line of what it works on that says something.
fn brief(target: &str) -> String {
    one_line(target.lines().find(|line| !line.trim().is_empty()).unwrap_or(""), MAX_ACTIVITY)
}

/// The program a session runs in, by how Claude Code was started.
fn host(entrypoint: &str, term_program: &str) -> &'static str {
    match entrypoint {
        "claude-vscode" => "vscode",
        "claude-desktop" => "desktop",
        "cli" if term_program == "vscode" => "vscode",
        "cli" => "terminal",
        _ => "",
    }
}

/// Whether a session shows its own permission prompt while a hook is still deciding. Seen where a program hosts the
/// session (an editor's extension, the desktop app, a script); not yet seen for a terminal.
fn alongside(entrypoint: &str) -> bool {
    entrypoint == "claude-vscode" || entrypoint == "claude-desktop" || entrypoint.starts_with("sdk-")
}

/// The session's name in Claude Code's own file, unless that is only the folder's name with two letters behind it.
fn title_in(registry: &str, id: &str) -> Option<String> {
    let file: Map<String, Value> = serde_json::from_str(registry).ok()?;
    if file.get("sessionId")?.as_str()? != id || file.get("nameSource").and_then(Value::as_str) == Some("derived") {
        return None;
    }
    Some(one_line(file.get("name")?.as_str()?, MAX_TITLE)).filter(|name| !name.is_empty())
}

/// The tokens the last answer had in its context, from the end of the transcript. Its format is not documented either:
/// anything unexpected and the island shows no figure.
fn context_used(tail: &str) -> Option<u64> {
    let line = tail.lines().rev().find(|line| line.contains("\"usage\""))?;
    let entry: Value = serde_json::from_str(line).ok()?;
    let usage = entry.get("message")?.get("usage")?;
    let part = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    Some(part("input_tokens") + part("cache_read_input_tokens") + part("cache_creation_input_tokens")).filter(|used| *used > 0)
}

/// The new file in the making. It starts as what the old one said.
struct Next {
    state: &'static str,
    detail: String,
    tool: String,
    target: String,
    options: Vec<String>,
    /// What the hook alone needs again: the prompt the session works on and when it came, and the call that waits.
    prompt: String,
    prompted: Option<u64>,
    waits_id: String,
    waits_call: String,
    calls: Vec<(String, String)>,
    context: Option<(u64, u64)>,
}

impl Next {
    /// Back at work on the prompt: what waited has been answered, or a new turn starts.
    fn work(&mut self) {
        self.state = "working";
        self.detail = self.prompt.clone();
        self.idle_tool();
        self.waits_id.clear();
        self.waits_call.clear();
    }

    fn idle_tool(&mut self) {
        self.tool.clear();
        self.target.clear();
        self.options.clear();
    }
}

fn state_name(name: &str) -> &'static str {
    match name {
        "working" => "working",
        "waiting_permission" => "waiting_permission",
        "waiting_question" => "waiting_question",
        "done" => "done",
        "idle" => "idle",
        _ => "",
    }
}

/// What `event` makes of the session's file.
pub fn step(event: &Event, around: &Around<'_>) -> Step {
    let Some(id) = event.session() else { return Step::Keep };
    let name = event.name();
    if name == "SessionEnd" {
        return Step::Remove;
    }
    // The session's file as it is: what the island shows and, under `hook`, what only this hook needs again.
    let old: Map<String, Value> = around
        .file
        .and_then(|(text, _)| serde_json::from_str::<Map<String, Value>>(text).ok())
        .filter(|file| file.get("session_id").and_then(Value::as_str) == Some(id))
        .unwrap_or_default();
    let was = |key: &str| old.get(key).and_then(Value::as_str).unwrap_or("");
    let kept = old.get("hook").and_then(Value::as_object);
    let remembered = |key: &str| kept.and_then(|m| m.get(key)).and_then(Value::as_str).unwrap_or("");
    let old_state = state_name(was("state"));
    let written = around.file.map_or(0, |(_, at)| at);
    let stale = old_state == "working" && around.now.saturating_sub(written) >= REFRESH;

    let mut next = Next {
        state: old_state,
        detail: was("detail").to_string(),
        tool: was("tool").to_string(),
        target: was("target").to_string(),
        options: Vec::new(),
        prompt: remembered("prompt").to_string(),
        prompted: kept.and_then(|m| m.get("prompted")).and_then(Value::as_u64),
        waits_id: remembered("waits_id").to_string(),
        waits_call: remembered("waits_call").to_string(),
        calls: kept
            .and_then(|m| m.get("calls"))
            .and_then(Value::as_array)
            .map(|calls| {
                calls
                    .iter()
                    .filter_map(|c| Some((c.get(0)?.as_str()?.to_string(), c.get(1)?.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        context: old.get("context_used").and_then(Value::as_u64).zip(old.get("context_size").and_then(Value::as_u64)),
    };

    let tool = event.text("tool_name");
    let target = target_of(tool, event.0.get("tool_input"));
    let this_call = call(tool, target);
    let call_id = event.text("tool_use_id");
    let batch: &[Value] = event.0.get("tool_calls").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let in_batch = |wanted: &dyn Fn(&str, &str, &str) -> bool| {
        batch.iter().any(|c| {
            let text = |key: &str| c.get(key).and_then(Value::as_str).unwrap_or("");
            wanted(text("tool_use_id"), text("tool_name"), &call(text("tool_name"), target_of(text("tool_name"), c.get("tool_input"))))
        })
    };
    let mut ask = false;

    match name {
        "SessionStart" => {
            // compacting in the middle of the work is not a new start
            if event.text("source") == "compact" {
                return Step::Keep;
            }
            next.state = "idle";
            next.detail.clear();
            next.idle_tool();
            next.prompt.clear();
            next.prompted = None;
            next.waits_id.clear();
            next.waits_call.clear();
            next.calls.clear();
        }
        "UserPromptSubmit" => {
            // What Claude Code puts in by itself comes in the middle of a turn or starts one, but it is not what the
            // session was asked: the line of the last real prompt stays, and the time still counts from that prompt.
            let prompt = event.text("prompt");
            if !own_notice(prompt) {
                next.prompt = first(prompt);
                next.prompted = Some(around.now);
            }
            next.work();
        }
        "PermissionRequest" => {
            // a question is told by its `PreToolUse`, which has the question
            if tool == "AskUserQuestion" || tool.is_empty() {
                return Step::Keep;
            }
            next.state = "waiting_permission";
            next.detail = this_call.clone();
            next.tool = one_line(tool, MAX_NAME);
            next.target = block(target, MAX_TARGET);
            next.options.clear();
            // The request does not name its call. The call's start did, a moment ago.
            next.waits_id = next.calls.iter().rev().find(|(_, c)| *c == this_call).map(|(id, _)| id.clone()).unwrap_or_default();
            next.waits_call = this_call;
            ask = around.answers && alongside(around.entrypoint) && !around.ask_id.is_empty();
        }
        "PreToolUse" => {
            if tool.is_empty() {
                return Step::Keep;
            }
            if tool == "AskUserQuestion" {
                let question = event.0.get("tool_input").and_then(|i| i.get("questions")).and_then(|q| q.get(0));
                next.state = "waiting_question";
                next.detail = one_line(question.and_then(|q| q.get("question")).and_then(Value::as_str).unwrap_or(""), MAX_DETAIL);
                next.idle_tool();
                next.options = question
                    .and_then(|q| q.get("options"))
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .filter_map(|o| o.get("label").and_then(Value::as_str))
                            .map(|label| one_line(label, MAX_NAME))
                            .filter(|label| !label.is_empty())
                            .take(MAX_OPTIONS)
                            .collect()
                    })
                    .unwrap_or_default();
                next.waits_id = call_id.to_string();
                next.waits_call.clear();
            } else if old_state.starts_with("waiting") {
                // another tool starts (a subagent's) while something waits: the one that waits still waits
                return Step::Keep;
            } else {
                if !call_id.is_empty() {
                    next.calls.retain(|(id, _)| id != call_id);
                    next.calls.push((call_id.to_string(), this_call));
                    let extra = next.calls.len().saturating_sub(MAX_CALLS);
                    next.calls.drain(..extra);
                }
                // a tool starts: the session works, whatever was last heard of it
                next.state = "working";
                next.detail = next.prompt.clone();
                next.tool = one_line(tool, MAX_NAME);
                next.target = brief(target);
                next.options.clear();
            }
        }
        "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
            let waited = match old_state {
                // by the call's id where both are known, else by what the call says
                "waiting_permission" if !next.waits_id.is_empty() && !call_id.is_empty() => call_id == next.waits_id,
                "waiting_permission" => this_call == next.waits_call,
                "waiting_question" => tool == "AskUserQuestion",
                _ => false,
            };
            if waited {
                next.work();
            } else if !stale {
                // nothing new; and never out of `done`: the event is late
                return Step::Keep;
            }
        }
        "PostToolBatch" => {
            let waited = match old_state {
                "waiting_permission" if !next.waits_id.is_empty() => in_batch(&|id, _, _| id == next.waits_id),
                "waiting_permission" => in_batch(&|_, _, call| call == next.waits_call),
                "waiting_question" => in_batch(&|_, tool, _| tool == "AskUserQuestion"),
                _ => false,
            };
            next.calls.retain(|(id, _)| !in_batch(&|batch_id, _, _| batch_id == id));
            if waited {
                next.work();
            } else if old_state == "working" && !next.tool.is_empty() {
                // the tools are done and Claude thinks again
                next.idle_tool();
            } else if !stale {
                return Step::Keep;
            }
        }
        "Stop" | "StopFailure" => {
            next.state = "done";
            next.detail = if name == "Stop" {
                first(event.text("last_assistant_message"))
            } else {
                let error = event.0.get("error").map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_string));
                one_line(error.as_deref().unwrap_or("error"), MAX_DETAIL)
            };
            next.idle_tool();
            next.waits_id.clear();
            next.waits_call.clear();
            next.calls.clear();
            if name == "Stop" {
                // counted anew with every answer; an answer that cannot be counted leaves no figure of an earlier one
                let size = event.0.get("context_window").and_then(|w| w.get("context_window_size")).and_then(Value::as_u64);
                next.context = around.transcript_tail.and_then(context_used).zip(size.filter(|size| *size > 0));
            }
        }
        "Interrupt" => {
            next.state = "idle";
            next.detail.clear();
            next.idle_tool();
            next.prompted = None;
            next.waits_id.clear();
            next.waits_call.clear();
            next.calls.clear();
        }
        _ => return Step::Keep,
    }
    if next.state.is_empty() {
        return Step::Keep;
    }
    if next.state == "working" {
        // At work with no prompt known (the hook or the file came later than it did): counted from here. Without a
        // time the island would count from the file's last writing, and start again with every tool.
        next.prompted.get_or_insert(around.now);
    }

    let text = |value: &str| Value::String(value.to_string());
    let cwd = [around.project_dir, event.text("cwd"), was("cwd")].into_iter().find(|path| !path.is_empty()).unwrap_or("");
    let mut file = Map::new();
    file.insert("v".into(), PROTOCOL.into());
    file.insert("session_id".into(), text(id));
    file.insert("state".into(), text(next.state));
    file.insert("project".into(), text(&one_line(folder_name(cwd), MAX_NAME)));
    file.insert("cwd".into(), text(cwd));
    file.insert("detail".into(), text(&next.detail));
    file.insert("source".into(), text(around.source));
    let mut put = |key: &str, value: &str| {
        if !value.is_empty() {
            file.insert(key.into(), text(value));
        }
    };
    put("host", host(around.entrypoint, around.term_program));
    let title = around.registry.and_then(|registry| title_in(registry, id));
    put("title", title.as_deref().unwrap_or(was("title")));
    put("model", [event.text("model"), was("model")].into_iter().find(|m| !m.is_empty()).unwrap_or(""));
    put("mode", [event.text("permission_mode"), was("mode")].into_iter().find(|m| !m.is_empty()).unwrap_or(""));
    put("tool", &next.tool);
    put("target", &next.target);
    if !next.options.is_empty() {
        file.insert("options".into(), next.options.iter().map(|o| text(o)).collect());
    }
    if let Some(prompted) = next.prompted.filter(|_| next.state != "idle") {
        file.insert("elapsed".into(), around.now.saturating_sub(prompted).into());
    }
    if let Some((used, size)) = next.context {
        file.insert("context_used".into(), used.into());
        file.insert("context_size".into(), size.into());
    }
    if ask {
        file.insert("ask".into(), text(around.ask_id));
        file.insert("ask_wait".into(), ASK_WAIT.into());
    }
    let mut hook = Map::new();
    hook.insert("prompt".into(), text(&next.prompt));
    if let Some(prompted) = next.prompted {
        hook.insert("prompted".into(), prompted.into());
    }
    hook.insert("waits_id".into(), text(&next.waits_id));
    hook.insert("waits_call".into(), text(&next.waits_call));
    hook.insert("calls".into(), next.calls.iter().map(|(id, call)| Value::Array(vec![text(id), text(call)])).collect());
    file.insert("hook".into(), Value::Object(hook));

    let file = Value::Object(file).to_string();
    if ask { Step::Ask { file, id: around.ask_id.to_string() } } else { Step::Write(file) }
}

/// An answer to a permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
}

/// The file the island answers a request with. It is called after the request's id, in the `answers` folder.
pub fn answer_file(id: &str, answer: Answer) -> String {
    let behavior = if answer == Answer::Allow { "allow" } else { "deny" };
    serde_json::json!({"v": PROTOCOL, "id": id, "behavior": behavior}).to_string()
}

/// What an answer file says, if it answers the request `id`. A file for another request, or one that says anything
/// but allow or deny, is no answer.
pub fn read_answer(text: &str, id: &str) -> Option<Answer> {
    let file: Map<String, Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if file.get("v")?.as_u64()? != PROTOCOL as u64 || file.get("id")?.as_str()? != id {
        return None;
    }
    match file.get("behavior")?.as_str()? {
        "allow" => Some(Answer::Allow),
        "deny" => Some(Answer::Deny),
        _ => None,
    }
}

/// The line with which a hook decides a permission request for Claude Code.
pub fn decision(answer: Answer) -> &'static str {
    match answer {
        Answer::Allow => r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#,
        Answer::Deny => {
            r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"Denied in the island."}}}"#
        }
    }
}

/// The session's file, if it still waits on the request `id`.
fn asking(file: &str, id: &str) -> Option<Map<String, Value>> {
    let file: Map<String, Value> = serde_json::from_str(file).ok()?;
    let waits = file.get("state").and_then(Value::as_str) == Some("waiting_permission");
    (waits && file.get("ask").and_then(Value::as_str) == Some(id)).then_some(file)
}

/// Whether the session's file still waits on the request `id`. Once it does not, a later event has moved the session
/// on and the hook that waits for the answer can go.
pub fn still_asks(file: &str, id: &str) -> bool {
    asking(file, id).is_some()
}

/// The session's file without the offer to answer the request `id`: nobody took it up. None when the file has moved on.
pub fn without_ask(file: &str, id: &str) -> Option<String> {
    let mut file = asking(file, id)?;
    file.remove("ask");
    file.remove("ask_wait");
    Some(Value::Object(file).to_string())
}

/// The session's file once the request `id` is answered, here or in the session's own window: back at work on the
/// prompt. `runs` says that it was allowed, so the tool that waited is the one at work now; an answer given in the
/// session's own window is not known, and shows no tool. None when the file has moved on by itself.
pub fn settled(file: &str, id: &str, now: u64, runs: bool) -> Option<String> {
    let mut file = asking(file, id)?;
    let hook = file.get("hook").and_then(Value::as_object).cloned().unwrap_or_default();
    file.insert("state".into(), "working".into());
    file.insert("detail".into(), hook.get("prompt").and_then(Value::as_str).unwrap_or("").into());
    let target = file.get("target").and_then(Value::as_str).map(brief).filter(|target| runs && !target.is_empty());
    for key in ["target", "options", "ask", "ask_wait"] {
        file.remove(key);
    }
    match target {
        Some(target) => {
            file.insert("target".into(), target.into());
        }
        None if !runs => {
            file.remove("tool");
        }
        None => {}
    }
    if let Some(prompted) = hook.get("prompted").and_then(Value::as_u64) {
        file.insert("elapsed".into(), now.saturating_sub(prompted).into());
    }
    if let Some(hook) = file.get_mut("hook").and_then(Value::as_object_mut) {
        hook.insert("waits_id".into(), "".into());
        hook.insert("waits_call".into(), "".into());
    }
    Some(Value::Object(file).to_string())
}

/// What Claude Code's own file about a session says of a prompt: whether the session waits for the user right now.
/// None when the file is about another session or cannot be read.
pub fn registry_waits(registry: &str, session: &str) -> Option<bool> {
    let file: Map<String, Value> = serde_json::from_str(registry).ok()?;
    (file.get("sessionId")?.as_str()? == session).then(|| file.get("status").and_then(Value::as_str) == Some("waiting"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::{self, Ask, Host, State};

    const ID: &str = "0b1c2d3e-aaaa-bbbb-cccc-1234567890ab";

    /// A session as the hook sees it: each event is one call of the hook, which finds the file the last one left.
    struct Run {
        file: Option<(String, u64)>,
        now: u64,
        entrypoint: &'static str,
        answers: bool,
        registry: Option<String>,
        tail: Option<String>,
    }

    impl Run {
        fn new() -> Run {
            Run { file: None, now: 1000, entrypoint: "claude-vscode", answers: false, registry: None, tail: None }
        }

        fn step(&mut self, event: Value) -> Step {
            let mut event = event;
            event.as_object_mut().unwrap().entry("session_id").or_insert(ID.into());
            event.as_object_mut().unwrap().entry("cwd").or_insert(r"C:\src\demo-app".into());
            let around = Around {
                now: self.now,
                file: self.file.as_ref().map(|(text, at)| (text.as_str(), *at)),
                entrypoint: self.entrypoint,
                term_program: "",
                project_dir: "",
                source: "windows",
                registry: self.registry.as_deref(),
                transcript_tail: self.tail.as_deref(),
                answers: self.answers,
                ask_id: "a1b2c3",
            };
            let step = super::step(&Event::parse(&event.to_string()).unwrap(), &around);
            match &step {
                Step::Write(file) | Step::Ask { file, .. } => self.file = Some((file.clone(), self.now)),
                Step::Remove => self.file = None,
                Step::Keep => {}
            }
            step
        }

        /// The event, and the session as the island then reads it.
        fn after(&mut self, event: Value) -> claude::Session {
            self.step(event);
            self.session()
        }

        fn session(&self) -> claude::Session {
            let (text, at) = self.file.as_ref().expect("no file");
            claude::parse(text, *at).expect("a file the island cannot read")
        }
    }

    fn ev(name: &str) -> Value {
        serde_json::json!({"hook_event_name": name, "permission_mode": "default"})
    }

    fn tool_ev(name: &str, tool: &str, input: Value, call_id: &str) -> Value {
        serde_json::json!({"hook_event_name": name, "permission_mode": "default", "model": "claude-haiku-5-5",
            "tool_name": tool, "tool_input": input, "tool_use_id": call_id})
    }

    fn bash(name: &str, command: &str, call_id: &str) -> Value {
        tool_ev(name, "Bash", serde_json::json!({"command": command}), call_id)
    }

    fn prompt(text: &str) -> Value {
        serde_json::json!({"hook_event_name": "UserPromptSubmit", "permission_mode": "default", "prompt": text})
    }

    fn batch(calls: &[(&str, &str, Value)]) -> Value {
        let calls: Vec<Value> =
            calls.iter().map(|(id, tool, input)| serde_json::json!({"tool_use_id": id, "tool_name": tool, "tool_input": input})).collect();
        serde_json::json!({"hook_event_name": "PostToolBatch", "permission_mode": "default", "tool_calls": calls})
    }

    #[test]
    fn a_session_from_its_start_to_its_end() {
        let mut run = Run::new();
        let s = run.after(serde_json::json!({"hook_event_name": "SessionStart", "source": "startup"}));
        assert_eq!((s.state, s.project.as_str(), s.source.as_str(), s.host), (State::Idle, "demo-app", "windows", Host::VsCode));
        assert_eq!(s.elapsed, None);

        run.now += 5;
        let s = run.after(prompt("# Task\n\nAdd a **retry** to the `uploader` and \"quote\" it\nsecond line"));
        assert_eq!((s.state, s.detail.as_str()), (State::Working, "Add a retry to the uploader and \"quote\" it"));
        assert_eq!((s.elapsed, s.mode.as_str(), s.tool.as_str()), (Some(0), "default", ""));

        run.now += 3;
        let s = run.after(tool_ev("PreToolUse", "Read", serde_json::json!({"file_path": r"C:\src\demo-app\src\upload.rs"}), "t1"));
        assert_eq!((s.state, s.tool.as_str(), s.target.as_str()), (State::Working, "Read", r"C:\src\demo-app\src\upload.rs"));
        assert_eq!((s.detail.as_str(), s.model.as_str(), s.elapsed), ("Add a retry to the uploader and \"quote\" it", "claude-haiku-5-5", Some(3)));
        // a tool that ends is no news
        assert_eq!(run.step(tool_ev("PostToolUse", "Read", serde_json::json!({"file_path": r"C:\src\demo-app\src\upload.rs"}), "t1")), Step::Keep);
        // the batch's end is: Claude thinks again
        let s = run.after(batch(&[("t1", "Read", serde_json::json!({"file_path": r"C:\src\demo-app\src\upload.rs"}))]));
        assert_eq!((s.state, s.tool.as_str(), s.target.as_str()), (State::Working, "", ""));
        assert_eq!(run.step(batch(&[])), Step::Keep);

        run.now += 4;
        let command = "cargo build --release &&\n  echo \"done\"";
        run.step(bash("PreToolUse", command, "t2"));
        let s = run.after(bash("PermissionRequest", command, ""));
        assert_eq!((s.state, s.detail.as_str()), (State::WaitingPermission, "Bash: cargo build --release && echo \"done\""));
        assert_eq!((s.tool.as_str(), s.target.as_str(), s.ask), ("Bash", command, None));
        // another call ends, and a batch without the one that waits (a subagent's)
        assert_eq!(run.step(bash("PostToolUse", "ls", "t9")), Step::Keep);
        assert_eq!(run.step(bash("PreToolUse", "ls -l", "t8")), Step::Keep);
        assert_eq!(run.step(batch(&[("t9", "Bash", serde_json::json!({"command": "ls"}))])), Step::Keep);
        run.now += 6;
        let s = run.after(bash("PostToolUse", command, "t2"));
        assert_eq!((s.state, s.detail.as_str(), s.tool.as_str(), s.elapsed), (State::Working, "Add a retry to the uploader and \"quote\" it", "", Some(13)));

        let question = serde_json::json!({"questions": [{"question": "Which layout should\nthe page use?", "options": [{"label": "Grid"}, {"label": "List"}]}]});
        let s = run.after(tool_ev("PreToolUse", "AskUserQuestion", question.clone(), "t3"));
        assert_eq!((s.state, s.detail.as_str()), (State::WaitingQuestion, "Which layout should the page use?"));
        assert_eq!(s.options, ["Grid", "List"]);
        assert_eq!(run.step(tool_ev("PermissionRequest", "AskUserQuestion", question.clone(), "")), Step::Keep);
        assert_eq!(run.step(batch(&[("t9", "Bash", serde_json::json!({"command": "ls"}))])), Step::Keep);
        let s = run.after(tool_ev("PostToolUse", "AskUserQuestion", question, "t3"));
        assert_eq!((s.state, s.options.len()), (State::Working, 0));

        run.now += 10;
        let mut stop = ev("Stop");
        stop["last_assistant_message"] = "\n**The flaky test is fixed.** It was a race in `setup`.\n\nMore below.".into();
        let s = run.after(stop);
        assert_eq!((s.state, s.detail.as_str(), s.elapsed), (State::Done, "The flaky test is fixed. It was a race in setup.", Some(23)));

        // compacting is not a new start; an interrupt is the end of the turn
        assert_eq!(run.step(serde_json::json!({"hook_event_name": "SessionStart", "source": "compact"})), Step::Keep);
        let s = run.after(ev("Interrupt"));
        assert_eq!((s.state, s.detail.as_str(), s.elapsed), (State::Idle, "", None));
        assert_eq!(run.step(ev("SessionEnd")), Step::Remove);
    }

    #[test]
    fn what_claude_code_puts_in_by_itself_is_not_the_user_s_prompt() {
        let mut run = Run::new();
        // as the first thing in a session: a turn, with nothing that was asked
        let s = run.after(prompt("<task-notification>\n<task-id>x</task-id>\n<status>completed</status>"));
        assert_eq!((s.state, s.detail.as_str(), s.elapsed), (State::Working, "", Some(0)));
        run.now += 30;
        assert_eq!(run.after(prompt("Fix the login")).elapsed, Some(0));
        run.now += 40;
        run.step(bash("PreToolUse", "ls", "t1"));
        run.now += 5;
        let s = run.after(prompt("  <system-reminder>\nA background task has ended."));
        // no tool is at work yet; the line is still what the user asked, and the time counts from there
        assert_eq!((s.state, s.detail.as_str(), s.elapsed, s.tool.as_str()), (State::Working, "Fix the login", Some(45), ""));
        // a message of an agent, whose tag says who sent it: in the middle of the turn, and long after its end
        let message = "<agent-message from=\"ade94eb40d061a313\">\nThe search is done.\n</agent-message>";
        run.now += 5;
        let s = run.after(prompt(message));
        assert_eq!((s.state, s.detail.as_str(), s.elapsed), (State::Working, "Fix the login", Some(50)));
        run.step(ev("Stop"));
        run.now += 4000;
        let s = run.after(prompt(message));
        assert_eq!((s.state, s.detail.as_str(), s.elapsed), (State::Working, "Fix the login", Some(4050)));
        // an interrupted turn is over: what comes then is counted by itself
        run.step(ev("Interrupt"));
        run.now += 5;
        assert_eq!(run.after(prompt(message)).elapsed, Some(0));
        // the user's own words, with whatever they hold, start the time anew
        for line in [
            "Fix <b>this</b>",
            "<3 it",
            "<Task> do it",
            "< a >",
            "<3 and x > y",
            "<a b > c",
            "<a x=\"1\"y=\"2\"> c",
            "<a x=\"1> c",
            "<pasted_content id=\"1\">",
            "<ide_selection>",
        ] {
            run.now += 7;
            let s = run.after(prompt(line));
            assert_eq!((s.detail.as_str(), s.elapsed), (line, Some(0)));
        }
        for tag in ["<a-b c=\"1\" d-e=\"x > y\" >", "<a\n b=\"\">"] {
            assert!(own_notice(tag), "{tag}");
        }
    }

    #[test]
    fn work_whose_prompt_was_not_seen_is_counted_from_its_first_tool() {
        let mut run = Run::new();
        assert_eq!(run.after(bash("PreToolUse", "ls", "t1")).elapsed, Some(0));
        run.now += 20;
        assert_eq!(run.after(bash("PreToolUse", "make", "t2")).elapsed, Some(20));
    }

    #[test]
    fn a_request_is_recognized_without_its_call_s_id_too() {
        // the start of the call was not seen (the hook came later than the session)
        let mut run = Run::new();
        run.step(prompt("go"));
        let s = run.after(tool_ev("PermissionRequest", "Write", serde_json::json!({"file_path": "notes.md", "content": "x"}), ""));
        assert_eq!((s.state, s.detail.as_str()), (State::WaitingPermission, "Write: notes.md"));
        assert_eq!(run.step(tool_ev("PostToolUse", "Write", serde_json::json!({"file_path": "other.md"}), "t5")), Step::Keep);
        assert_eq!(run.step(batch(&[("t5", "Write", serde_json::json!({"file_path": "other.md"}))])), Step::Keep);
        // refused: only its batch says so
        let s = run.after(batch(&[("t4", "Write", serde_json::json!({"file_path": "notes.md"}))]));
        assert_eq!(s.state, State::Working);
        // and a failure of the call itself
        run.step(tool_ev("PermissionRequest", "Write", serde_json::json!({"file_path": "notes.md"}), ""));
        assert_eq!(run.after(tool_ev("PostToolUseFailure", "Write", serde_json::json!({"file_path": "notes.md"}), "t6")).state, State::Working);
    }

    #[test]
    fn events_that_come_the_other_way_round_do_no_harm() {
        // the request before the start of its call
        let mut run = Run::new();
        run.step(prompt("go"));
        run.step(bash("PermissionRequest", "make", ""));
        assert_eq!(run.step(bash("PreToolUse", "make", "t1")), Step::Keep);
        assert_eq!(run.after(bash("PostToolUse", "make", "t1")).state, State::Working);

        // a batch's end after the answer's
        let mut stop = ev("Stop");
        stop["last_assistant_message"] = "Done.".into();
        run.step(stop);
        assert_eq!(run.step(batch(&[("t1", "Bash", serde_json::json!({"command": "make"}))])), Step::Keep);
        assert_eq!(run.step(bash("PostToolUse", "make", "t1")), Step::Keep);
        assert_eq!(run.session().state, State::Done);

        // a tool's start before the prompt that asked for it
        let s = run.after(bash("PreToolUse", "ls", "t2"));
        assert_eq!((s.state, s.tool.as_str()), (State::Working, "Bash"));
        let s = run.after(prompt("next"));
        assert_eq!((s.state, s.detail.as_str(), s.tool.as_str()), (State::Working, "next", ""));
    }

    #[test]
    fn long_work_is_written_again_so_that_it_does_not_look_abandoned() {
        let mut run = Run::new();
        run.step(prompt("go"));
        run.now += REFRESH - 1;
        assert_eq!(run.step(bash("PostToolUse", "ls", "t1")), Step::Keep);
        run.now += 1;
        let s = run.after(bash("PostToolUse", "ls", "t1"));
        assert_eq!((s.state, s.elapsed, s.updated_at), (State::Working, Some(REFRESH), 1000 + REFRESH));
        // what is done stays done
        run.step(ev("Stop"));
        run.now += REFRESH;
        assert_eq!(run.step(bash("PostToolUse", "ls", "t1")), Step::Keep);
    }

    #[test]
    fn where_the_session_runs_and_what_it_is_called() {
        let mut run = Run::new();
        for (entrypoint, host) in [("claude-vscode", Host::VsCode), ("claude-desktop", Host::Desktop), ("cli", Host::Terminal), ("sdk-cli", Host::Unknown)] {
            run.entrypoint = entrypoint;
            assert_eq!(run.after(prompt("go")).host, host, "{entrypoint}");
        }
        assert_eq!(host("cli", "vscode"), "vscode");

        let registry = |name_source: &str, session: &str| {
            serde_json::json!({"pid": 7, "sessionId": session, "name": "Fix login\nredirect", "nameSource": name_source, "status": "busy"}).to_string()
        };
        run.registry = Some(registry("auto", ID));
        assert_eq!(run.after(prompt("go")).title, "Fix login redirect");
        // the file of another session under the same number, a name that only repeats the folder, no file: the title stays
        for other in [Some(registry("auto", "another")), Some(registry("derived", ID)), Some("{".into()), None] {
            run.registry = other;
            assert_eq!(run.after(prompt("go")).title, "Fix login redirect");
        }
        let mut fresh = Run::new();
        fresh.registry = Some(registry("derived", ID));
        assert_eq!(fresh.after(prompt("go")).title, "");
        // the project comes from where the session was started, which the environment says
        let around = Around {
            now: 1,
            file: None,
            entrypoint: "cli",
            term_program: "",
            project_dir: "C:/src/other project/",
            source: "windows",
            registry: None,
            transcript_tail: None,
            answers: false,
            ask_id: "",
        };
        let Step::Write(file) = super::step(&Event::parse(&serde_json::json!({"session_id": ID, "hook_event_name": "UserPromptSubmit", "cwd": r"C:\src\other project\docs", "prompt": "x"}).to_string()).unwrap(), &around) else {
            panic!("nothing written")
        };
        let s = claude::parse(&file, 1).unwrap();
        assert_eq!((s.project.as_str(), s.cwd.as_str()), ("other project", "C:/src/other project/"));
    }

    #[test]
    fn the_context_is_measured_when_an_answer_is_done() {
        let mut run = Run::new();
        run.step(prompt("go"));
        let usage = |input: u64| {
            serde_json::json!({"type": "assistant", "message": {"model": "m", "usage": {"input_tokens": input, "cache_read_input_tokens": 400000, "cache_creation_input_tokens": 10000, "output_tokens": 99}}}).to_string()
        };
        run.tail = Some(format!("cut off at the start of the tail\n{}\n{}\n{{\"type\":\"ai-title\",\"aiTitle\":\"x\"}}\n", usage(1), usage(12)));
        let mut stop = ev("Stop");
        stop["context_window"] = serde_json::json!({"context_window_size": 1_000_000});
        assert_eq!(run.after(stop.clone()).context, Some((410_012, 1_000_000)));
        // kept through the next turn, until the next answer is counted
        assert_eq!(run.after(prompt("more")).context, Some((410_012, 1_000_000)));
        assert_eq!(run.after(bash("PreToolUse", "ls", "t1")).context, Some((410_012, 1_000_000)));
        // an answer that cannot be counted leaves no figure of an earlier one: a transcript that says nothing, none
        // at all, an event without the window's size
        run.tail = Some("{\"type\":\"user\"}\nnot json \"usage\"\n".into());
        assert_eq!(run.after(stop.clone()).context, None);
        run.tail = None;
        assert_eq!(run.after(stop).context, None);
        let mut fresh = Run::new();
        fresh.tail = Some(usage(5));
        assert_eq!(fresh.after(ev("Stop")).context, None);
        // an answer that failed says nothing about the context: the last count stays
        run.tail = Some(usage(7));
        let mut counted = ev("Stop");
        counted["context_window"] = serde_json::json!({"context_window_size": 1_000_000});
        assert_eq!(run.after(counted).context, Some((410_007, 1_000_000)));
        assert_eq!(run.after(ev("StopFailure")).context, Some((410_007, 1_000_000)));
    }

    #[test]
    fn the_island_is_offered_the_answer_where_the_session_asks_alongside() {
        let mut run = Run::new();
        run.step(prompt("go"));
        // not while the island takes no answers
        assert!(matches!(run.step(bash("PermissionRequest", "make", "")), Step::Write(_)));
        run.answers = true;
        for (entrypoint, offered) in [("claude-vscode", true), ("claude-desktop", true), ("sdk-cli", true), ("cli", false), ("", false)] {
            run.entrypoint = entrypoint;
            let step = run.step(bash("PermissionRequest", "make", ""));
            assert_eq!(matches!(step, Step::Ask { ref id, .. } if id == "a1b2c3"), offered, "{entrypoint}");
            let ask = run.session().ask;
            assert_eq!(ask, offered.then(|| Ask { id: "a1b2c3".into(), wait: ASK_WAIT }), "{entrypoint}");
        }
        // a question is not a request to allow
        run.entrypoint = "claude-vscode";
        let question = serde_json::json!({"questions": [{"question": "Which?"}]});
        assert!(matches!(run.step(tool_ev("PreToolUse", "AskUserQuestion", question, "t1")), Step::Write(_)));
        assert_eq!(run.session().ask, None);
    }

    #[test]
    fn an_answer_is_taken_only_for_its_own_request() {
        assert_eq!(read_answer(&answer_file("a1b2c3", Answer::Allow), "a1b2c3"), Some(Answer::Allow));
        assert_eq!(read_answer(&answer_file("a1b2c3", Answer::Deny), "a1b2c3"), Some(Answer::Deny));
        assert_eq!(read_answer(&answer_file("a1b2c3", Answer::Allow), "zzz"), None);
        for text in ["", "{", "[]", r#"{"v":1,"id":"a1b2c3"}"#, r#"{"v":1,"id":"a1b2c3","behavior":"maybe"}"#, r#"{"v":2,"id":"a1b2c3","behavior":"allow"}"#, r#"{"id":"a1b2c3","behavior":"allow"}"#] {
            assert_eq!(read_answer(text, "a1b2c3"), None, "{text}");
        }
        assert!(decision(Answer::Allow).contains(r#""behavior":"allow""#));
        assert!(decision(Answer::Deny).contains(r#""behavior":"deny""#));
        for line in [decision(Answer::Allow), decision(Answer::Deny)] {
            assert!(serde_json::from_str::<Value>(line).is_ok() && !line.contains('\n'));
        }
    }

    #[test]
    fn an_answered_request_puts_the_session_back_to_work() {
        let mut run = Run::new();
        run.answers = true;
        run.step(prompt("build it"));
        run.step(bash("PreToolUse", "make", "t1"));
        let Step::Ask { file, id } = run.step(bash("PermissionRequest", "make", "")) else { panic!("no request") };
        assert!(still_asks(&file, &id) && !still_asks(&file, "another"));

        // denied, or answered where the island cannot see how: no tool is at work that it knows of
        let settled = settled(&file, &id, run.now + 7, false).unwrap();
        let s = claude::parse(&settled, run.now + 7).unwrap();
        assert_eq!((s.state, s.detail.as_str(), s.tool.as_str(), s.ask, s.elapsed), (State::Working, "build it", "", None, Some(7)));
        // settled once: the file no longer waits, so a second answer finds nothing to do
        assert_eq!(super::settled(&settled, &id, run.now + 8, true), None);
        assert!(!still_asks(&settled, &id));
        // allowed: the command that waited runs
        let allowed = super::settled(&file, &id, run.now + 7, true).unwrap();
        let s = claude::parse(&allowed, run.now + 7).unwrap();
        assert_eq!((s.state, s.detail.as_str(), s.tool.as_str(), s.target.as_str(), s.ask), (State::Working, "build it", "Bash", "make", None));

        let plain = without_ask(&file, &id).unwrap();
        let s = claude::parse(&plain, run.now).unwrap();
        assert_eq!((s.state, s.ask, s.target.as_str()), (State::WaitingPermission, None, "make"));
        assert_eq!(without_ask(&plain, &id), None);
        assert_eq!(without_ask("{", &id), None);

        // the call that waited is still recognized when it ends after the answer
        run.file = Some((settled, run.now + 7));
        assert_eq!(run.step(bash("PostToolUse", "make", "t1")), Step::Keep);
    }

    #[test]
    fn claude_code_s_own_file_says_whether_the_session_waits() {
        let file = |status: &str| serde_json::json!({"sessionId": ID, "status": status, "waitingFor": "permission prompt"}).to_string();
        assert_eq!(registry_waits(&file("waiting"), ID), Some(true));
        assert_eq!(registry_waits(&file("busy"), ID), Some(false));
        assert_eq!(registry_waits(&file("waiting"), "another"), None);
        assert_eq!(registry_waits(r#"{"sessionId":"x"}"#, "x"), Some(false));
        assert_eq!(registry_waits("", ID), None);
    }

    #[test]
    fn an_event_that_is_none_changes_nothing() {
        let mut run = Run::new();
        assert_eq!(run.step(ev("Notification")), Step::Keep);
        assert_eq!(run.step(serde_json::json!({"hook_event_name": "Stop", "session_id": "../x"})), Step::Keep);
        assert_eq!(run.step(serde_json::json!({"hook_event_name": "Stop", "session_id": ".hidden"})), Step::Keep);
        assert_eq!(run.step(serde_json::json!({"hook_event_name": "PreToolUse"})), Step::Keep);
        assert_eq!(run.step(serde_json::json!({"hook_event_name": "PostToolUse", "tool_name": "Bash"})), Step::Keep);
        assert!(run.file.is_none());
        assert!(Event::parse("").is_none() && Event::parse("[1]").is_none());
        // the file of another session under this one's name is not this one's memory
        run.file = Some((r#"{"v":1,"session_id":"another","state":"waiting_permission","hook":{"prompt":"theirs"}}"#.into(), 1));
        assert_eq!(run.after(ev("Stop")).detail, "");
    }
}
