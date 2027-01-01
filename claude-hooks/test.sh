#!/bin/bash
# Checks state.sh and install.sh: made-up events in the shape Claude Code sends them, and settings files of several
# kinds. Everything happens in a temporary folder; ~/.claude/settings.json is only read, to try the installer on a copy.
#
#     claude-hooks/test.sh
#
# Needs bash, jq and flock. Prints one line for each check, ends with the count and exits 1 if one failed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/rustyisland-hooks.XXXXXX")
trap 'rm -rf "$work"' EXIT
pass=0 fail=0
ok() { if [ "$1" = yes ]; then pass=$((pass + 1)); echo "ok   $2"; else fail=$((fail + 1)); echo "FAIL $2 ${3:-}"; fi; }

# the hook where the installer would put it, the island's folder, and the hook's memory, all inside the temporary folder
hook=$work/hooks/rustyisland-state.sh
out=$work/island
mkdir -p "$work/hooks" "$out" "$work/run"
cp "$here/state.sh" "$hook"
chmod 755 "$hook"
export XDG_RUNTIME_DIR=$work/run WSL_DISTRO_NAME=Ubuntu
# a home folder of its own, so that nothing of yours is read: only the installer's checks look at your settings
real_config=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
export HOME=$work/home
mkdir -p "$HOME"
unset CLAUDE_PROJECT_DIR CLAUDE_ENV_FILE CLAUDE_CODE_ENTRYPOINT CLAUDE_PID TERM_PROGRAM CLAUDE_CONFIG_DIR
sid=0b1c2d3e-aaaa-bbbb-cccc-1234567890ab

# the hook writes the state file in the background: wait for it
settle() {
    local n=0
    while pgrep -f "flock|$hook" >/dev/null 2>&1 && [ $n -lt 50 ]; do sleep 0.02; n=$((n + 1)); done
    sleep 0.08
}
# ev <json>: runs the hook as Claude Code does; it must print nothing and exit 0
ev() {
    local o rc
    o=$(printf '%s' "$1" | "$hook" "$out" 2>&1)
    rc=$?
    settle
    if [ $rc -ne 0 ] || [ -n "$o" ]; then echo "   !! exit $rc, output: [$o]"; fail=$((fail + 1)); fi
}
# expect <what> <jq filter on the state file> <expected>
expect() {
    local got
    if [ -f "$out/$sid.json" ]; then got=$(jq -r "$2" "$out/$sid.json" 2>&1); else got='(no file)'; fi
    ok "$([ "$got" = "$3" ] && echo yes)" "$1: $got" "(expected [$3])"
}
stamp() { stat -c %Y.%N "$out/$sid.json"; }
# an event's first fields, in the order Claude Code 2.1 sends them
base() { printf '"session_id":"%s","transcript_path":"/home/u/.claude/projects/-home-u-code-demo-app/%s.jsonl","cwd":"/home/u/code/demo-app","prompt_id":"cdf0d597-5dfc-415f-b0ff-2cb3242c7c1d","permission_mode":"default","effort":{"level":"medium"},"model":"claude-x","context_window":{"context_window_size":1000000}' "$sid" "$sid"; }
start() { printf '{"session_id":"%s","transcript_path":"/t","cwd":"/home/u/code/demo-app","hook_event_name":"SessionStart","source":"%s"}' "$sid" "$1"; }
# bash_tool <command>: starts a command the way Claude Code's Bash tool does, the session's env file first
bash_tool() {
    local q=${1//\'/\'\"\'\"\'}
    bash -c "$(cat "$envfile")
: && eval '$q' < /dev/null && pwd -P >| /dev/null"
    settle
}

echo "== the hook: a session from its start to its end"
ev "$(start startup)"
expect "SessionStart" '.state + " " + .project + " " + .source + " v" + (.v | tostring)' 'idle demo-app wsl:Ubuntu v1'
ev "{$(base),\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"# Task\\n\\nAdd a **retry** to the \`uploader\` and \\\"quote\\\" it\\nsecond line\"}"
expect "UserPromptSubmit" '.state + ": " + .detail' 'working: Add a retry to the uploader and "quote" it'
before=$(stamp)
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"/home/u/code/demo-app/src/main.rs\"},\"tool_response\":{\"content\":\"x\"}}"
ok "$([ "$before" = "$(stamp)" ] && echo yes)" "a tool call while working writes nothing"
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"cargo build --release && echo \\\"done\\\"\",\"description\":\"Build\"},\"permission_suggestions\":[]}"
expect "PermissionRequest" '.state + ": " + .detail' 'waiting_permission: Bash: cargo build --release && echo "done"'
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"/a\"},\"tool_response\":{}}"
expect "another tool of the batch finishes" .state waiting_permission
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"ls\"},\"tool_response\":{}}"
expect "another Bash command finishes" .state waiting_permission
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"cargo build --release && echo \\\"done\\\"\",\"description\":\"Build\"},\"tool_response\":{\"stdout\":\"ok\"}}"
expect "the command that waited finishes" '.state + ": " + .detail' 'working: Add a retry to the uploader and "quote" it'
ev "{$(base),\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"AskUserQuestion\",\"tool_input\":{\"questions\":[{\"question\":\"Which layout should the page use?\",\"header\":\"Layout\",\"options\":[{\"label\":\"A\"},{\"label\":\"B\"}]}]},\"tool_use_id\":\"toolu_1\"}"
expect "PreToolUse of AskUserQuestion" '.state + ": " + .detail' 'waiting_question: Which layout should the page use?'
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"AskUserQuestion\",\"tool_input\":{\"questions\":[{\"question\":\"Which layout should the page use?\"}]}}"
expect "its PermissionRequest changes nothing" .state waiting_question
ev "{$(base),\"hook_event_name\":\"PostToolBatch\",\"tool_calls\":[{\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"/a\"},\"tool_use_id\":\"toolu_9\",\"tool_response\":\"x\"}]}"
expect "a batch without the question ends" .state waiting_question
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"AskUserQuestion\",\"tool_input\":{\"questions\":[{\"question\":\"Which layout should the page use?\"}]},\"tool_response\":{\"answers\":{}}}"
expect "the question is answered" .state working
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":\"/home/u/code/demo-app/notes.md\",\"content\":\"hello\"}}"
expect "PermissionRequest for a file" '.state + ": " + .detail' 'waiting_permission: Write: /home/u/code/demo-app/notes.md'
ev "{$(base),\"hook_event_name\":\"PostToolBatch\",\"tool_calls\":[{\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"/a\"},\"tool_use_id\":\"toolu_9\",\"tool_response\":\"x\"}]}"
expect "a batch without the call that waits ends (a subagent's)" .state waiting_permission
ev "{$(base),\"hook_event_name\":\"PostToolBatch\",\"tool_calls\":[{\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":\"/home/u/code/demo-app/notes.md\",\"content\":\"hello\"},\"tool_use_id\":\"toolu_2\"}]}"
expect "refused: its batch ends" .state working
ev "{$(base),\"hook_event_name\":\"Stop\",\"stop_hook_active\":false,\"last_assistant_message\":\"## Summary\\n\\nThe flaky test is **fixed**. It was a race in \`setup\`.\\n\\n- detail\",\"background_tasks\":[],\"session_crons\":[]}"
expect "Stop" '.state + ": " + .detail' 'done: The flaky test is fixed. It was a race in setup.'
ev "$(start compact)"
expect "SessionStart after compacting changes nothing" .state 'done'
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"make all\"}}"
ev "{$(base),\"hook_event_name\":\"Interrupt\",\"source\":\"user\",\"reason\":\"permission_denied\",\"via\":\"client\"}"
expect "Interrupt" '.state + ": " + .detail' 'idle: '
ev "{$(base),\"hook_event_name\":\"StopFailure\",\"error\":\"rate_limit\"}"
expect "StopFailure" '.state + ": " + .detail' 'done: rate_limit'

echo "== the hook: events it must cope with"
ev "{$(base),\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"go on\"}"
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"make all\"}}"
{ printf '{%s,"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"make all"},"tool_response":{"stdout":"' "$(base)"; head -c 3000000 /dev/zero | tr '\0' 'x'; printf '"}}'; } >"$work/big.json"
o=$("$hook" "$out" <"$work/big.json" 2>&1); rc=$?
settle
ok "$([ $rc -eq 0 ] && [ -z "$o" ] && echo yes)" "an event of 3 MB: exit $rc, no output"
expect "and it is read" '.state + ": " + .detail' 'working: go on'
pad=$(head -c 5000 /dev/zero | tr '\0' 'p')
ev "{\"transcript_path\":\"/$pad\",\"hook_event_name\":\"Stop\",\"last_assistant_message\":\"Late fields work.\",\"cwd\":\"/home/u/code/demo-app\",\"session_id\":\"$sid\"}"
expect "fields in another order, far from the start" '.state + ": " + .detail' 'done: Late fields work.'
export CLAUDE_PROJECT_DIR=/home/u/code/other-project
ev "{$(base),\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"hi there\"}"
unset CLAUDE_PROJECT_DIR
expect "CLAUDE_PROJECT_DIR comes before cwd" '.project + " " + .cwd' 'other-project /home/u/code/other-project'
files=$(find "$out" -type f | wc -l)
ev 'not json at all'
ev "{\"session_id\":\"../../etc/passwd\",\"hook_event_name\":\"Stop\"}"
ev "{$(base),\"hook_event_name\":\"SomethingNew\"}"
o=$(printf '%s' "{$(base),\"hook_event_name\":\"Stop\"}" | "$hook" 2>&1); rc=$?
ok "$([ $rc -eq 0 ] && [ -z "$o" ] && [ "$files" = "$(find "$out" -type f | wc -l)" ] && echo yes)" "no JSON, a bad id, an unknown event, no folder: nothing written, nothing said"
o=$(printf '%s' "{$(base),\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"x\"}" | "$hook" "$work/not-there" 2>&1); rc=$?
settle
ok "$([ $rc -eq 0 ] && [ -z "$o" ] && [ ! -e "$work/not-there" ] && echo yes)" "no island folder: exit 0, silent, folder not made"

echo "== the hook: a Bash command that was allowed starts"
envfile=$work/session-env/sessionstart-hook-0.sh
mkdir -p "$work/session-env"
export CLAUDE_ENV_FILE=$envfile
ev "$(start resume)"
ev "$(start resume)"
ev "$(start compact)"
unset CLAUDE_ENV_FILE
ok "$([ "$(wc -l <"$envfile")" = 1 ] && bash -n "$envfile" && sh -n "$envfile" && echo yes)" "SessionStart puts one line into the session's env file, once"
cmd='sleep 0.05 && echo "it'\''s built" > /dev/null'
ev "{$(base),\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"build it\"}"
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":$(jq -n --arg c "$cmd" '{command: $c, description: "Build"}')}"
bash_tool 'echo hello > /dev/null'
expect "another command starts" .state waiting_permission
bash_tool "$cmd"
expect "the command that waits starts" '.state + ": " + .detail' 'working: build it'
before=$(stamp)
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":$(jq -n --arg c "$cmd" '{command: $c}'),\"tool_response\":{\"stdout\":\"\"},\"duration_ms\":60}"
bash_tool 'echo hello > /dev/null'
ok "$([ "$before" = "$(stamp)" ] && echo yes)" "its end, and a command while nothing waits, write nothing"
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":\"/home/u/code/demo-app/notes.md\",\"content\":\"hello\"}}"
bash_tool 'echo hello > /dev/null'
expect "a command starts while another tool waits" .state waiting_permission
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"ls\"}}"
bash_tool 'ls -la' >/dev/null
bash_tool 'echo ls' >/dev/null
expect "commands that only hold the waiting one's text start" .state waiting_permission
bash_tool 'ls' >/dev/null
expect "the short command itself starts" .state working
long="echo $(head -c 100000 /dev/zero | tr '\0' 'b') > /dev/null"
ev "{$(base),\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"Bash\",\"tool_input\":$(jq -n --arg c "$long" '{command: $c}')}"
bash_tool "$long"
expect "a command of 100 kB waits and starts" .state working
mv "$hook" "$hook.away"
o=$(bash -c "$(cat "$envfile")
: && eval 'echo still-runs' < /dev/null" 2>&1); rc=$?
mv "$hook.away" "$hook"
ok "$([ "$o" = still-runs ] && [ $rc -eq 0 ] && echo yes)" "the env file's line with the hook gone: the command runs all the same"
ev "{$(base),\"hook_event_name\":\"SessionEnd\",\"reason\":\"other\"}"
sleep 0.2
ok "$([ ! -e "$out/$sid.json" ] && [ -z "$(ls -A "$work/run/rustyisland-claude" 2>/dev/null)" ] && [ -z "$(ls -A "$out")" ] && echo yes)" "SessionEnd: the state file and the hook's memory are gone"

echo "== the hook: where the session runs, and what Claude Code calls it"
pre() { printf '{%s,"hook_event_name":"PreToolUse","tool_name":"%s","tool_input":%s,"tool_use_id":"toolu_3"}' "$(base)" "$1" "$2"; }
prompt() { printf '{%s,"hook_event_name":"UserPromptSubmit","prompt":"%s"}' "$(base)" "$1"; }
asks() { printf '{%s,"hook_event_name":"PermissionRequest","tool_name":"%s","tool_input":%s}' "$(base)" "$1" "$2"; }
batch() { printf '{%s,"hook_event_name":"PostToolBatch","tool_calls":[]}' "$(base)"; }
stop() { printf '{%s,"hook_event_name":"Stop","last_assistant_message":"All done."}' "$(base)"; }
for pair in claude-vscode:vscode claude-desktop:desktop cli:terminal sdk-ts:none something:none; do
    CLAUDE_CODE_ENTRYPOINT=${pair%:*} ev "$(prompt hello)"
    expect "host for ${pair%:*}" '.host // "none"' "${pair#*:}"
done
TERM_PROGRAM=vscode CLAUDE_CODE_ENTRYPOINT=cli ev "$(prompt hello)"
expect "host for cli in VS Code's terminal" .host vscode
TERM_PROGRAM=vscode CLAUDE_CODE_ENTRYPOINT=claude-desktop ev "$(prompt hello)"
expect "VS Code's terminal changes nothing else" .host desktop
ev "$(prompt hello)"
expect "no entrypoint: no host" 'has("host")' false

export CLAUDE_CONFIG_DIR=$work/claude-config CLAUDE_PID=4242
about=$CLAUDE_CONFIG_DIR/sessions/4242.json
mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
# session_file <status> [name source] [session id]: the file Claude Code keeps about the running session
session_file() { printf '{"pid":4242,"sessionId":"%s","name":"Fix the uploader","nameSource":"%s","status":"%s"}' "${3:-$sid}" "${2:-user}" "$1" >"$about.new" && mv "$about.new" "$about"; }
ev "$(prompt hello)"
expect "no session file: no title" '.state + " " + (has("title") | tostring)' 'working false'
session_file busy
ev "$(prompt hello)"
expect "the session's name is the title" .title 'Fix the uploader'
session_file busy derived
ev "$(prompt hello)"
expect "a derived name is not" 'has("title")' false
session_file busy user another-session
ev "$(prompt hello)"
expect "another session's file is not used" 'has("title")' false
printf '{"sessionId":"%s","na' "$sid" >"$about"
ev "$(prompt 'half a file')"
expect "half a session file: written all the same, without title" '.detail + " " + (has("title") | tostring)' 'half a file false'
printf '[1]' >"$about"
ev "$(prompt 'a list')"
expect "a session file of another shape" '.detail' 'a list'
rm -f "${about:?}"

echo "== the hook: model, mode, and the tool at work"
# act <json>: runs the hook's activity mode; like ev, it must print nothing and exit 0
act() {
    local o rc
    o=$(printf '%s' "$1" | "$hook" "$out" --activity 2>&1)
    rc=$?
    settle
    if [ $rc -ne 0 ] || [ -n "$o" ]; then echo "   !! exit $rc, output: [$o]"; fail=$((fail + 1)); fi
}
memory=$work/run/rustyisland-claude/$sid
memsum() { sha256sum <"$memory"; }
# unchanged <what> <ev or act> <event>: neither the state file nor the memory file is written
unchanged() {
    local before sum
    before=$(stamp) sum=$(memsum)
    "$2" "$3"
    ok "$([ "$before" = "$(stamp)" ] && [ "$sum" = "$(memsum)" ] && echo yes)" "$1"
}
shows='(has("tool") or has("target")) | tostring'
ev "$(prompt 'use tools')"
expect "model and mode" '.model + " " + .mode' 'claude-x default'
expect "a new turn shows no tool" "$shows" false
ev "{\"session_id\":\"$sid\",\"cwd\":\"/home/u/code/demo-app\",\"permission_mode\":\"plan\",\"hook_event_name\":\"UserPromptSubmit\",\"prompt\":\"use tools\"}"
expect "the model is remembered, the mode is the event's" '.model + " " + .mode' 'claude-x plan'
read_a=$(pre Read '{"file_path":"/home/u/code/demo-app/a.rs"}')
unchanged "normal mode: a tool that starts writes nothing" ev "$read_a"
unchanged "normal mode: a batch's end while working writes nothing" ev "$(batch)"
sum=$(memsum)
act "$read_a"
expect "activity: the tool that starts" '.state + ": " + .detail + " | " + .tool + " " + .target' 'working: use tools | Read /home/u/code/demo-app/a.rs'
expect "the rest of the file stays" '.model + " " + .mode + " " + .project' 'claude-x plan demo-app'
ok "$([ "$sum" = "$(memsum)" ] && echo yes)" "the memory file is byte for byte as it was"
unchanged "normal mode: its end writes nothing" ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"/a\"},\"tool_response\":{}}"
long=$(head -c 300 /dev/zero | tr '\0' 'a')
act "$(pre Bash "$(jq -cn --arg c "$long"$'\nsecond' '{command: $c}')")"
expect "a long command: one line of 200" '.tool + " " + (.target | length | tostring) + " " + (.target | test("second") | tostring)' 'Bash 200 false'
act "$(pre TodoWrite '{"todos":[]}')"
expect "a tool with no target keeps none of the last one" '.tool + " " + (has("target") | tostring)' 'TodoWrite false'
sum=$(memsum)
act "$(batch)"
expect "activity: the batch ends, no tool" '.state + " " + ((has("tool") or has("target")) | tostring)' 'working false'
ok "$([ "$sum" = "$(memsum)" ] && echo yes)" "again without touching the memory file"
unchanged "activity: a question's PreToolUse is not its business" act "$(pre AskUserQuestion '{"questions":[{"question":"Which?"}]}')"
unchanged "activity: nor is any other event" act "$(stop)"
ev "$(prompt 'time the tools')"
sleep 1.2
act "$read_a"
expect "an activity write says how long by now" '.elapsed | (. >= 1 and . < 30) | tostring' true
sleep 1.1
act "$(batch)"
expect "at the batch's end too" '.elapsed | (. >= 2 and . < 30) | tostring' true

act "$read_a"
multi=$'make one &&\n\tmake "two"\nmake three'
ev "$(asks Bash "$(jq -cn --arg c "$multi" '{command: $c}')")"
expect "a normal write that follows wins; the waiting command is whole" '.state + "|" + .tool + "|" + .target' "waiting_permission|Bash|$multi"
unchanged "activity while a permission waits: a tool starts" act "$read_a"
unchanged "activity while a permission waits: a batch ends" act "$(batch)"
ev "$(asks Bash "$(jq -cn --arg c "$(head -c 2500 /dev/zero | tr '\0' 'c')" '{command: $c}')")"
expect "a waiting command is cut at 2000" '.target | length' 2000

# a late activity write and a permission request, both waiting for the writers' lock
ev "$(prompt 'race')"
flock "$memory.lock" sleep 1 &
holder=$!
sleep 0.2
printf '%s' "$read_a" | "$hook" "$out" --activity &
late=$!
sleep 0.2
ev "$(asks Write '{"file_path":"/n"}')"
wait "$holder" "$late"
settle
expect "a late activity write hides nothing" '.state + " " + .tool' 'waiting_permission Write'

ev "$(pre AskUserQuestion '{"questions":[{"question":"Which?","options":[{"label":"One"},{"label":"Two"},{"label":"3"},{"label":"4"},{"label":"5"},{"label":"6"},{"label":"7"}]}]}')"
expect "a question's options, six at most" '.state + " " + (.options | join(","))' 'waiting_question One,Two,3,4,5,6'
expect "a question shows no tool" "$shows" false
unchanged "activity while a question waits: a tool starts" act "$read_a"
unchanged "activity while a question waits: a batch ends" act "$(batch)"
ev "$(stop)"
expect "done: no tool, no options" '.state + " " + ((has("tool") or has("target") or has("options")) | tostring)' 'done false'
unchanged "activity while done: a tool starts" act "$read_a"
unchanged "activity while done: a batch ends" act "$(batch)"
ev "{$(base),\"hook_event_name\":\"Interrupt\",\"source\":\"user\"}"
unchanged "activity while idle: a tool starts" act "$read_a"
unchanged "activity while idle: a batch ends" act "$(batch)"
ev "{$(base),\"hook_event_name\":\"SessionEnd\",\"reason\":\"other\"}"
sleep 0.2
act "$read_a"
act "$(batch)"
ok "$([ ! -e "$out/$sid.json" ] && [ -z "$(ls -A "$work/run/rustyisland-claude")" ] && echo yes)" "activity with no memory file: nothing is made"

echo "== the hook: how long the turn takes"
ev "{$(base),\"hook_event_name\":\"SessionEnd\",\"reason\":\"other\"}"
ev "$(start startup)"
expect "no prompt yet: no elapsed" 'has("elapsed")' false
ev "$(prompt 'time it')"
expect "at the prompt" .elapsed 0
sleep 1.2
ev "$(stop)"
expect "at the end, how long it took" '.elapsed | (. >= 1 and . < 30 and . == floor) | tostring' true
ev "{$(base),\"hook_event_name\":\"Interrupt\",\"source\":\"user\"}"
expect "after Interrupt: no elapsed" '.state + " " + (has("elapsed") | tostring)' 'idle false'

echo "== the hook: prompts that Claude Code puts in itself"
notice='<task-notification>\n<task-id>x</task-id>\n<status>completed</status>\n</task-notification>'
ev "{$(base),\"hook_event_name\":\"SessionEnd\",\"reason\":\"other\"}"
ev "$(start startup)"
ev "$(prompt "$notice")"
expect "as the first prompt of a session: no detail" '.state + " [" + .detail + "]"' 'working []'
ev "$(prompt 'run the build')"
sleep 2.2
ev "$(stop)"
ev "$(prompt "$notice")"
expect "after a real prompt: that one stays" '.state + ": " + .detail' 'working: run the build'
expect "and the turn's clock starts anew" '.elapsed | (. == 0 or . == 1) | tostring' true
expect "with no tool" '(has("tool") or has("target")) | tostring' false
ev "$(asks Bash '{"command":"ls"}')"
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"ls\"},\"tool_response\":{}}"
expect "later writes repeat the real prompt" '.state + ": " + .detail' 'working: run the build'
ev "$(prompt '  \n <system-reminder>\nnote\n</system-reminder>')"
expect "after white space too" .detail 'run the build'
ev "$(prompt '<local-command-stdout>done</local-command-stdout>')"
expect "and for another tag" .detail 'run the build'
for own in 'Fix <b>this</b>' '<3 it' '<Task> do it'; do
    ev "$(prompt "$own")"
    expect "the user's own: $own" .detail "$own"
done
ev "$(prompt 'look at this\n<task-notification>')"
expect "a tag on a later line is the user's too" .detail 'look at this'

echo "== the hook: how full the context is"
transcript=$work/transcript.jsonl
stop_of() { printf '{"session_id":"%s","transcript_path":"%s","cwd":"/home/u/code/demo-app","hook_event_name":"Stop","context_window":{"context_window_size":200000},"last_assistant_message":"Counted."}' "$sid" "$1"; }
counted='(.context_used // "none" | tostring) + " of " + (.context_size // "none" | tostring)'
{
    head -c 200000 /dev/zero | tr '\0' 'z'
    printf '\n{"type":"assistant","message":{"usage":{"input_tokens":1,"cache_read_input_tokens":2,"cache_creation_input_tokens":3}}}\n'
    printf '{"type":"assistant","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":2000,"cache_creation_input_tokens":300,"output_tokens":9999}}}\n'
    printf '{"type":"user","message":{"content":"the \\"usage\\" of it"}}\n'
} >"$transcript"
ev "$(stop_of "$transcript")"
expect "Stop counts the transcript's last usage" "$counted" '2310 of 200000'
ev "$(prompt again)"
expect "and later files repeat it" "$counted" '2310 of 200000'
printf '{"toolUseResult":{"usage":{"input_tokens":5}}}\n' >>"$transcript"
ev "$(stop_of "$transcript")"
expect "a last usage of another shape: neither field" "$counted" 'none of none'
ev "$(stop_of /t)"
expect "no transcript: neither field" "$counted" 'none of none'

echo "== the hook: how much of the plan is used"
# without the made-up config folder of the sections above, which comes back after this one
sessions_config=$CLAUDE_CONFIG_DIR
unset CLAUDE_CONFIG_DIR
config=$HOME/.claude.json
usage=$out/usage/wsl-Ubuntu.json
# cache <value of cachedUsageUtilization> [file]: Claude Code's config file, with other things in it
cache() { printf '{"numStartups":3,"oauthAccount":{"emailAddress":"u@example.com"},"cachedUsageUtilization":%s,"other":"x"}' "$1" >"${2:-$config}"; }
# figures <five_hour> <seven_day>
figures() { printf '{"accountUuid":"11112222-secret","fetchedAtMs":1798790013123,"utilization":{"five_hour":%s,"seven_day":%s,"seven_day_opus":{"utilization":7}}}' "$1" "$2"; }
used() { cat "${1:-$usage}" 2>/dev/null || echo '(no file)'; }
# written <what> <expected content> [file]
written() { local got; got=$(used "${3:-}"); ok "$([ "$got" = "$2" ] && echo yes)" "$1: $got" "(expected [$2])"; }
five='{"utilization":39,"utilization_precise":38.5,"resets_at":"2027-01-01T14:20:00+00:00","limit":null}'
week='{"utilization":24,"utilization_precise":24,"resets_at":"2027-01-08T02:30:00+00:00"}'
both='{"v":1,"fetched":1798790013,"five_hour":{"used":38.5,"resets":"2027-01-01T14:20:00+00:00"},"week":{"used":24,"resets":"2027-01-08T02:30:00+00:00"}}'
ev "$(stop)"
ok "$([ ! -e "$out/usage" ] && echo yes)" "no config file: nothing made"
cache "$(figures "$five" "$week")"
for event in "$(prompt hi)" "$(asks Bash '{"command":"ls"}')" "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":{},\"tool_response\":{}}" \
    "$(batch)" "{$(base),\"hook_event_name\":\"StopFailure\",\"error\":\"x\"}" "{$(base),\"hook_event_name\":\"Interrupt\"}"; do
    ev "$event"
done
act "$(pre Read '{"file_path":"/a"}')"
ok "$([ ! -e "$out/usage" ] && echo yes)" "other events do not write the figures"
ev "$(stop)"
written "Stop: both windows, the precise figure, and nothing else of the file" "$both"
ok "$([ "$(ls -A "$out/usage")" = wsl-Ubuntu.json ] && echo yes)" "named after the source, no temporary file left"
before=$(stat -c %Y.%N "$usage")
ev "$(stop)"
ok "$([ -n "$before" ] && [ "$before" = "$(stat -c %Y.%N "$usage")" ] && echo yes)" "the same figures are not written again"
for bad in '{"accountUuid":"a"}' "$(figures null null)" "$(figures '{"utilization":"39"}' null)" '"soon"' \
    '{"utilization":{"five_hour":{"utilization":1}}}' 'null,"x":{'; do
    cache "$bad"
    ev "$(stop)"
    written "left alone: ${bad:0:50}" "$both"
done
printf '{"numStartups":3}' >"$config"
ev "$(stop)"
written "no key: the older file stays" "$both"
cache "$(figures '{"utilization":41,"utilization_precise":null,"resets_at":5}' null)"
ev "$(start startup)"
written "SessionStart: the plain figure, no reset, a null window left out" '{"v":1,"fetched":1798790013,"five_hour":{"used":41}}'
cache "$(figures null "$week")"
ev "$(start compact)"
written "after compacting too: only the week" '{"v":1,"fetched":1798790013,"week":{"used":24,"resets":"2027-01-08T02:30:00+00:00"}}'
cache "$(figures "$five" "$week")"
WSL_DISTRO_NAME='' ev "$(stop)"
written "outside WSL" "$both" "$out/usage/linux.json"
WSL_DISTRO_NAME='My Distro(2)' ev "$(stop)"
written "a name that cannot be a file's" "$both" "$out/usage/wsl-My-Distro-2-.json"
mkdir -p "$work/other-config"
cache "$(figures "$five" null)" "$work/other-config/.claude.json"
CLAUDE_CONFIG_DIR=$work/other-config ev "$(stop)"
written "CLAUDE_CONFIG_DIR's file when it is set" '{"v":1,"fetched":1798790013,"five_hour":{"used":38.5,"resets":"2027-01-01T14:20:00+00:00"}}'
o=$(printf '%s' "$(stop)" | "$hook" "$work/not-there" 2>&1); rc=$?
settle
ok "$([ $rc -eq 0 ] && [ -z "$o" ] && [ ! -e "$work/not-there" ] && echo yes)" "no island folder: nothing made"
rm -f "${config:?}" "${usage:?}" "${out:?}/usage/linux.json" "${out:?}/usage/wsl-My-Distro-2-.json"
rmdir "$out/usage"
export CLAUDE_CONFIG_DIR=$sessions_config

echo "== the hook: the island answers a permission request"
export CLAUDE_CODE_ENTRYPOINT=claude-vscode
answers=$out/answers
request=$(asks Bash '{"command":"make all"}')
allow='{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}'
deny='{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"Denied in the island."}}}'
# ask_start [json]: the hook in the background, as Claude Code runs it; what it prints is kept
ask_start() {
    printf '%s' "${1:-$request}" >"$work/request.json"
    "$hook" "$out" <"$work/request.json" >"$work/stdout" 2>"$work/stderr" &
    hook_pid=$!
}
# waits for a new request to be in the state file (an ended session's may still stand there), and puts its id in $asked
ask_id() {
    local n=0 last=${asked:-}
    while [ $n -lt 200 ]; do
        asked=$(jq -r '.ask // empty' "$out/$sid.json" 2>/dev/null)
        [ -n "$asked" ] && [ "$asked" != "$last" ] && return
        sleep 0.02
        n=$((n + 1))
    done
}
ack() { ask_id; : >"$answers/$asked.seen"; }
answer() { printf '{"v":1,"id":"%s","behavior":"%s"}' "${2:-$asked}" "$1" >"$answers/answer.tmp" && mv "$answers/answer.tmp" "$answers/$asked.json"; }
running() { kill -0 "$hook_pid" 2>/dev/null; }
# ask_end <what> <expected output>: the hook must end by itself, and say exactly that
ask_end() {
    local n=0 rc=none got
    while running && [ $n -lt 250 ]; do sleep 0.02; n=$((n + 1)); done
    if running; then kill -KILL "$hook_pid"; fi
    wait "$hook_pid"
    rc=$?
    settle
    got=$(cat "$work/stdout")
    ok "$([ $rc -eq 0 ] && [ "$got" = "$2" ] && [ ! -s "$work/stderr" ] && echo yes)" "$1: exit $rc [$got] $(cat "$work/stderr")"
}
no_files() { ok "$([ -z "$(ls -A "$answers")" ] && echo yes)" "$1: its files are gone"; }

ev "$(prompt 'ask me')"
ev "$request"
expect "no answers folder: nothing offered, at once" '.state + " " + ((has("ask") or has("ask_wait")) | tostring)' 'waiting_permission false'
mkdir -p "$answers"
CLAUDE_CODE_ENTRYPOINT=cli ev "$request"
expect "a terminal: nothing offered" '.state + " " + (has("ask") | tostring)' 'waiting_permission false'
ev "$(asks AskUserQuestion '{"questions":[{"question":"Which?"}]}')"
ok "$([ -z "$(ls -A "$answers")" ] && echo yes)" "AskUserQuestion: nothing offered"

ev "$(prompt 'ask me')"
t0=$(date +%s%N)
ask_start
ask_end "nobody acknowledges" ''
ms=$((($(date +%s%N) - t0) / 1000000))
ok "$([ $ms -ge 1900 ] && [ $ms -lt 4500 ] && echo yes)" "after about two seconds: $ms ms"
expect "the offer is taken out" '.state + " " + .target + " " + ((has("ask") or has("ask_wait")) | tostring)' 'waiting_permission make all false'

for entry in claude-vscode claude-desktop sdk-py; do
    ev "$(prompt 'ask me')"
    CLAUDE_CODE_ENTRYPOINT=$entry ask_start
    ack
    expect "$entry: offered" '.state + " " + (.ask | test("^[0-9a-f]{32}$") | tostring) + " " + (.ask_wait | tostring)' 'waiting_permission true 3600'
    answer allow
    ask_end "$entry: allowed" "$allow"
    expect "back at work, the tool runs" '.state + ": " + .detail + " | " + .tool + " " + .target + " " + ((has("ask") or has("ask_wait")) | tostring)' 'working: ask me | Bash make all false'
    no_files "$entry"
done
ev "$(prompt 'ask me')"
ask_start
ack
answer deny
ask_end "denied" "$deny"
expect "back at work, no tool" '.state + ": " + .detail + " " + ((has("tool") or has("ask")) | tostring)' 'working: ask me false'
no_files "denied"

ask_start
ack
answer allow
ask_end "allowed once more" "$allow"
act "$(batch)"
expect "its batch ends: the allowed tool goes" '.state + " " + ((has("tool") or has("target")) | tostring)' 'working false'
# the ten-minute refresh, made due by hand; it can only be once the machine has been up that long
if [ "$(cut -d. -f1 /proc/uptime)" -ge 600 ]; then
    sed -i '2s/.*/0/' "$memory"
    ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Read\",\"tool_input\":{},\"tool_response\":{}}"
    expect "and the refresh does not bring it back" '.state + " " + ((has("tool") or has("target")) | tostring)' 'working false'
fi

ask_start
ack
for bad in "$(printf '{"v":1,"id":"%032d","behavior":"allow"}' 0)" 'not json' "{\"v\":2,\"id\":\"$asked\",\"behavior\":\"allow\"}" \
    "{\"v\":1,\"id\":\"$asked\",\"behavior\":\"yes\"}" "{\"v\":1,\"id\":\"$asked\",\"behavior\":\"allow\"} trailing" '[]'; do
    printf '%s' "$bad" >"$answers/$asked.json"
    sleep 0.7
    ok "$(running && [ ! -e "$answers/$asked.json" ] && [ ! -s "$work/stdout" ] && echo yes)" "not an answer, deleted: ${bad:0:60}"
done
answer allow
ask_end "then a real one" "$allow"

session_file busy
ev "$(prompt 'ask me')"
ask_start
ack
sleep 0.6
ok "$(running && echo yes)" "a session file that never said waiting is not believed"
session_file waiting
sleep 0.6
ok "$(running && echo yes)" "the session waits: so does the hook"
session_file busy
ask_end "answered in the session's window" ''
expect "the island is told" '.state + ": " + .detail + " " + ((has("tool") or has("ask")) | tostring)' 'working: ask me false'
no_files "answered in the window"
# pretty-printed, and answered before the island has even acknowledged
printf '{\n  "sessionId": "%s",\n  "status": "waiting"\n}\n' "$sid" >"$about"
ask_start
ask_id
sleep 0.3
printf '{\n  "sessionId": "%s",\n  "status": "idle"\n}\n' "$sid" >"$about"
ask_end "answered in the window before the acknowledgement" ''
expect "the island is told as well" '.state + " " + (has("ask") | tostring)' 'working false'
rm -f "${about:?}"

ask_start
ack
ev "{$(base),\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"make all\"},\"tool_response\":{}}"
ask_end "a later event of the session" ''
expect "its state stays" '.state + " " + (has("ask") | tostring)' 'working false'
no_files "a later event"

ask_start
ack
first=$asked
first_pid=$hook_pid
printf '%s' "$(asks Write '{"file_path":"/n"}')" >"$work/request2.json"
"$hook" "$out" <"$work/request2.json" >"$work/stdout2" 2>"$work/stderr2" &
second_pid=$!
n=0
while kill -0 "$first_pid" 2>/dev/null && [ $n -lt 100 ]; do sleep 0.02; n=$((n + 1)); done
ok "$(! kill -0 "$first_pid" 2>/dev/null && [ ! -s "$work/stdout" ] && [ ! -e "$answers/$first.seen" ] && echo yes)" "a newer request ends the older wait"
hook_pid=$second_pid
ack
answer allow
n=0
while running && [ $n -lt 250 ]; do sleep 0.02; n=$((n + 1)); done
settle
ok "$([ "$asked" != "$first" ] && [ "$(cat "$work/stdout2")" = "$allow" ] && echo yes)" "and is answered itself"

ask_start
ack
kill -TERM "$hook_pid"
ask_end "SIGTERM" ''
no_files "SIGTERM"

ask_start
ack
ev "{$(base),\"hook_event_name\":\"SessionEnd\",\"reason\":\"other\"}"
ask_end "the session ends" ''
no_files "the session ends"
ok "$([ ! -e "$out/$sid.json" ] && echo yes)" "and no state file is left"
rmdir "$answers"
unset CLAUDE_CODE_ENTRYPOINT CLAUDE_CONFIG_DIR CLAUDE_PID

# ---- the installer, each time with a config folder of its own ----
ours='any(.hooks[]?; (.command // "") | contains("rustyisland-state.sh"))'
same() { [ "$(jq -S -c . "$1")" = "$(jq -S -c . "$2")" ]; }
# the settings without our entries, to compare with what was there before
without_ours() { jq -S -c "if .hooks then .hooks |= (with_entries(.value |= map(select($ours | not)) | select(.value | length > 0))) else . end | if .hooks == {} then del(.hooks) else . end" "$1"; }
count_ours() { jq -r "[.hooks[][] | select($ours)] | length" "$1"; }
# The installer asks which versions of Claude Code are here. It gets a home folder and a claude command made up for it,
# on a PATH without the machine's own.
vhome=$work/vhome fakebin=$work/bin
mkdir -p "$vhome" "$fakebin"
clean_path=$(printf '%s' "$PATH" | tr ':' '\n' | while IFS= read -r d; do [ -x "$d/claude" ] || printf '%s:' "$d"; done)
clean_path=${clean_path%:}
# claude_says <what claude --version prints> [where]: the made-up command
claude_says() { printf '#!/bin/sh\necho "%s"\n' "$1" >"${2:-$fakebin/claude}"; chmod 755 "${2:-$fakebin/claude}"; }
claude_says '2.1.358 (Claude Code)'
inst() { HOME=$vhome PATH=$fakebin:$clean_path CLAUDE_CONFIG_DIR=$cfg sh "$here/install.sh" "$@" </dev/null; }
# fake_stop <settings> <folder>: runs the command registered for Stop as Claude Code would, and says whether a file came
fake_stop() {
    local command
    command=$(jq -r ".hooks.Stop[] | select($ours) | .hooks[0].command" "$1")
    printf '%s' '{"session_id":"installer-test","transcript_path":"/t","cwd":"/home/u/code/demo-app","hook_event_name":"Stop","last_assistant_message":"Installed fine."}' | sh -c "$command"
    sleep 0.4
    [ "$(jq -r '.state + "|" + .detail' "$2/installer-test.json" 2>/dev/null)" = "done|Installed fine." ] && echo yes
    rm -f "$2/installer-test.json"
}

echo "== the installer: no settings file yet"
cfg=$work/c1
inst --dir "$out" >/dev/null 2>&1; rc=$?
ok "$([ $rc -eq 0 ] && [ "$(jq -r '.hooks | keys | length' "$cfg/settings.json")" = 12 ] && [ -x "$cfg/hooks/rustyisland-state.sh" ] && echo yes)" "install: 12 events registered, the hook copied"
ok "$(fake_stop "$cfg/settings.json" "$out")" "the registered command writes the state file"
inst --remove >/dev/null 2>&1; rc=$?
ok "$([ $rc -eq 0 ] && [ "$(jq -c . "$cfg/settings.json")" = '{}' ] && [ ! -e "$cfg/hooks/rustyisland-state.sh" ] && echo yes)" "remove: the settings are {} again, the hook is gone"

echo "== the installer: a copy of your own settings"
cfg=$work/c2
mkdir -p "$cfg"
if [ -f "$real_config/settings.json" ]; then
    # without this hook's own entries: it may well be installed already
    without_ours "$real_config/settings.json" >"$work/own.json"
    cp "$work/own.json" "$cfg/settings.json"
    inst --dir "$out" >/dev/null 2>&1; rc=$?
    ok "$([ $rc -eq 0 ] && [ "$(count_ours "$cfg/settings.json")" = 14 ] && echo yes)" "install: 14 entries of ours"
    ok "$([ "$(without_ours "$cfg/settings.json")" = "$(jq -S -c . "$work/own.json")" ] && echo yes)" "everything that was there is still there, unchanged"
    ok "$(cmp -s "$cfg/settings.json.before-rustyisland" "$work/own.json" && echo yes)" "the file as it was is kept beside it, byte for byte"
    sum=$(sha256sum <"$cfg/settings.json")
    inst --dir "$out" >/dev/null 2>&1
    ok "$([ "$sum" = "$(sha256sum <"$cfg/settings.json")" ] && echo yes)" "a second install changes nothing"
    ok "$(fake_stop "$cfg/settings.json" "$out")" "the registered command writes the state file"
    inst --remove >/dev/null 2>&1
    ok "$(same "$cfg/settings.json" "$work/own.json" && echo yes)" "remove: the settings are what they were"
else
    echo "     (no settings.json of yours here: skipped)"
fi

echo "== the installer: what it registers, and over an older install"
cfg=$work/c12
inst --dir "$out" >/dev/null 2>&1
groups() { jq -c "[.hooks.$1[] | [.matcher, .hooks[0].timeout, .hooks[0].async, (.hooks[0].command | endswith(\" --activity\"))]]" "$cfg/settings.json"; }
ok "$([ "$(count_ours "$cfg/settings.json")" = 14 ] && echo yes)" "fourteen entries"
ok "$([ "$(groups PreToolUse)" = '[["AskUserQuestion",5,null,false],[null,5,true,true]]' ] && echo yes)" "PreToolUse: the question, and every tool without waiting"
ok "$([ "$(groups PostToolBatch)" = '[[null,5,null,false],[null,5,true,true]]' ] && echo yes)" "PostToolBatch: once waited for, once not"
ok "$([ "$(jq -r '.hooks.PreToolUse | .[1].hooks[0].command == .[0].hooks[0].command + " --activity"' "$cfg/settings.json")" = true ] && echo yes)" "the same hook and folder, with --activity"
ok "$([ "$(jq -c '[.hooks | to_entries[] | .key as $k | .value[].hooks[] | select(.timeout != 5) | [$k, .timeout]]' "$cfg/settings.json")" = '[["PermissionRequest",3630]]' ] && echo yes)" "PermissionRequest has 3630 seconds, the others 5"
cp "$cfg/settings.json" "$work/c12.json"
# as first installed: twelve entries, every timeout 5
first='.hooks |= with_entries(.value |= map(select(.hooks[0].async != true))) | .hooks.PermissionRequest[0].hooks[0].timeout = 5'
# as the version in between installed: twelve, and every tool waited for
between='.hooks |= with_entries(.value |= map(select(.hooks[0].async != true))) | del(.hooks.PreToolUse[0].matcher)'
for older in "$first" "$between"; do
    jq "$older" "$work/c12.json" >"$cfg/settings.json"
    ok "$([ "$(count_ours "$cfg/settings.json")" = 12 ] && echo yes)" "an older form: 12 entries"
    inst --dir "$out" >/dev/null 2>&1
    ok "$([ "$(count_ours "$cfg/settings.json")" = 14 ] && same "$cfg/settings.json" "$work/c12.json" && echo yes)" "is replaced, not doubled"
done
inst --remove >/dev/null 2>&1
ok "$([ "$(jq -c . "$cfg/settings.json")" = '{}' ] && echo yes)" "remove takes out both kinds"

echo "== the installer: the copy of the settings from before the hook"
cfg=$work/c13
copy=$cfg/settings.json.before-rustyisland
mkdir -p "$cfg"
echo '{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"notify-send done"}]}]}}' >"$cfg/settings.json"
cp "$cfg/settings.json" "$work/c13.json"
inst --dir "$out" >/dev/null 2>&1
ok "$(cmp -s "$copy" "$work/c13.json" && echo yes)" "first install: the copy is the original"
said=$(inst --dir "$work/other-island" 2>&1)
ok "$(grep -q other-island "$cfg/settings.json" && cmp -s "$copy" "$work/c13.json" && echo yes)" "an update leaves the copy alone"
ok "$(printf '%s' "$said" | grep -qF "as it was before the hook: $copy" && echo yes)" "and still names it"
inst --remove >/dev/null 2>&1
ok "$([ "$(count_ours "$cfg/settings.json")" = 0 ] && cmp -s "$copy" "$work/c13.json" && echo yes)" "remove leaves the copy alone"
echo '{"model":"y"}' >"$cfg/settings.json"
cp "$cfg/settings.json" "$work/c13.json"
inst --dir "$out" >/dev/null 2>&1
ok "$(cmp -s "$copy" "$work/c13.json" && echo yes)" "a fresh install replaces a copy left from earlier"
rm -f "${copy:?}"
cp "$cfg/settings.json" "$work/c13.json"
inst --dir "$work/other-island" >/dev/null 2>&1
ok "$(cmp -s "$copy" "$work/c13.json" && echo yes)" "with no copy there, one is made even when the hook is in"

echo "== the installer: the versions of Claude Code, and the entry for Interrupt"
extensions=$vhome/.vscode-server/extensions
has_interrupt() { jq -r "[.hooks.Interrupt[]? | select($ours)] | length" "$cfg/settings.json"; }
# with_versions <what> <entries> [line expected]: a fresh install with the versions that are made up just now
n=0
with_versions() {
    local said line
    n=$((n + 1))
    cfg=$work/v$n
    said=$(inst --dir "$out" 2>&1)
    line=$(printf '%s' "$said" | grep '^left out' || :)
    ok "$([ "$(count_ours "$cfg/settings.json")" = "$2" ] && [ "$(has_interrupt)" = $(($2 - 13)) ] && [ "$line" = "${3:-}" ] && echo yes)" "$1: $2 entries${line:+, $line}"
}
old_line='left out the entry for Interrupt: Claude Code 2.1.319 here does not know that event'
none_line='left out the entry for Interrupt: no Claude Code was found here to ask for its version'
with_versions "claude 2.1.358" 14
claude_says '2.1.319 (Claude Code)'
with_versions "claude 2.1.319" 13 "$old_line"
claude_says '2.2.0 (Claude Code)'
with_versions "claude 2.2.0 is later" 14
claude_says '3.0.1 (Claude Code)'
with_versions "claude 3.0.1 is later" 14
claude_says '2.1.1000 (Claude Code)'
with_versions "the numbers are compared as numbers" 14
claude_says '2.1.358 (Claude Code)'
mkdir -p "$extensions/anthropic.claude-code-2.1.319-linux-x64" "$extensions/anthropic.claude-code-2.1.400-linux-x64"
with_versions "an older extension beside a new claude" 13 "$old_line"
rmdir "$extensions/anthropic.claude-code-2.1.319-linux-x64"
with_versions "only new ones" 14
rm -f "${fakebin:?}/claude"
with_versions "the extension alone" 14
rmdir "$extensions/anthropic.claude-code-2.1.400-linux-x64"
with_versions "no claude and no extension" 13 "$none_line"
claude_says 'command not found: nonsense 9'
with_versions "a version that cannot be read" 13 "$none_line"
rm -f "${fakebin:?}/claude"
mkdir -p "$vhome/.local/bin"
claude_says '2.1.319 (Claude Code)' "$vhome/.local/bin/claude"
with_versions "claude in ~/.local/bin, not on PATH" 13 "$old_line"
rm -f "${vhome:?}/.local/bin/claude"
# an install with the entry, beside someone else's for the same event, and then an older Claude Code appears
cfg=$work/c14
mkdir -p "$cfg"
echo '{"hooks":{"Interrupt":[{"hooks":[{"type":"command","command":"my-own"}]}]}}' >"$cfg/settings.json"
claude_says '2.1.358 (Claude Code)'
inst --dir "$out" >/dev/null 2>&1
ok "$([ "$(count_ours "$cfg/settings.json")" = 14 ] && [ "$(has_interrupt)" = 1 ] && echo yes)" "fourteen, beside someone else's Interrupt"
claude_says '2.1.319 (Claude Code)'
inst --dir "$out" >/dev/null 2>&1
ok "$([ "$(count_ours "$cfg/settings.json")" = 13 ] && [ "$(has_interrupt)" = 0 ] && [ "$(jq -c '.hooks.Interrupt' "$cfg/settings.json")" = '[{"hooks":[{"type":"command","command":"my-own"}]}]' ] && echo yes)" "run again beside 2.1.319: ours goes, theirs stays"
claude_says '2.1.358 (Claude Code)'

echo "== the installer: settings of other kinds"
cfg=$work/c3
inst --dir "$work/old-island" >/dev/null 2>&1
inst --dir "$out" >/dev/null 2>&1
ok "$([ "$(count_ours "$cfg/settings.json")" = 14 ] && ! grep -q old-island "$cfg/settings.json" && echo yes)" "an older install with another folder is replaced"
cfg=$work/c4
mkdir -p "$cfg"
cat >"$cfg/settings.json" <<'J'
{
    "model": "x",
    "hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": "notify-send done"}, {"type": "command", "command": "'/old/place/rustyisland-state.sh' '/x'"}]}],
        "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "my-guard"}]}],
        "Notification": [{"hooks": [{"type": "command", "command": "beep"}]}]
    },
    "permissions": {"allow": ["Bash(ls:*)"]}
}
J
cp "$cfg/settings.json" "$work/c4.json"
inst --dir "$out" >/dev/null 2>&1
ok "$([ "$(jq -c '.hooks.Stop[0]' "$cfg/settings.json")" = '{"hooks":[{"type":"command","command":"notify-send done"}]}' ] && echo yes)" "a group shared with another hook keeps the other one"
ok "$([ "$(jq -r '.hooks.PreToolUse | length' "$cfg/settings.json")" = 3 ] && [ "$(jq -r '.hooks.PreToolUse[0].hooks[0].command' "$cfg/settings.json")" = my-guard ] && [ "$(jq -c 'keys_unsorted' "$cfg/settings.json")" = '["model","hooks","permissions"]' ] && echo yes)" "other hooks stay first, the other settings keep their order"
inst --remove >/dev/null 2>&1
jq 'del(.hooks.Stop[0].hooks[1])' "$work/c4.json" >"$work/c4-expected.json"
ok "$(same "$cfg/settings.json" "$work/c4-expected.json" && echo yes)" "remove takes only ours out"
cfg=$work/c5
mkdir -p "$cfg"
printf '{\n  // my settings\n  "model": "x"\n}\n' >"$cfg/settings.json"
sum=$(sha256sum <"$cfg/settings.json")
inst --dir "$out" >/dev/null 2>&1; rc=$?
ok "$([ $rc -ne 0 ] && [ "$sum" = "$(sha256sum <"$cfg/settings.json")" ] && [ ! -e "$cfg/hooks" ] && echo yes)" "settings that are not JSON: refused, left as they are"
cfg=$work/c6
mkdir -p "$cfg" "$work/dotfiles"
echo '{"model":"x"}' >"$work/dotfiles/claude-settings.json"
ln -s "$work/dotfiles/claude-settings.json" "$cfg/settings.json"
inst --dir "$out" >/dev/null 2>&1
ok "$([ -L "$cfg/settings.json" ] && [ "$(count_ours "$work/dotfiles/claude-settings.json")" = 14 ] && echo yes)" "settings.json that is a link stays a link"
cfg=$work/c7
odd="$work/it's here/claude"
mkdir -p "$odd"
inst --dir "$odd" >/dev/null 2>&1
ok "$(fake_stop "$cfg/settings.json" "$odd")" "a folder with a space and a quote in its name"
cfg=$work/c8
mkdir -p "$cfg"
echo '{"model":"x","hooks":{}}' >"$cfg/settings.json"
sum=$(sha256sum <"$cfg/settings.json")
inst --remove >/dev/null 2>&1; rc=$?
ok "$([ $rc -eq 0 ] && [ "$sum" = "$(sha256sum <"$cfg/settings.json")" ] && echo yes)" "remove where nothing was installed changes nothing"
cfg=$work/c9
inst --bogus >/dev/null 2>&1; rc=$?
ok "$([ $rc -eq 2 ] && [ ! -e "$cfg" ] && echo yes)" "an unknown argument: exit 2, nothing written"
if command -v wslpath >/dev/null 2>&1; then
    cfg=$work/c10
    inst --dir 'C:\Users\Public\island\claude' >/dev/null 2>&1
    ok "$(jq -r '.hooks.Stop[0].hooks[0].command' "$cfg/settings.json" | grep -q "'$(wslpath -u 'C:\Users\Public')/island/claude'$" && echo yes)" "a Windows path for --dir becomes the WSL path"
    cfg=$work/c11
    inst >/dev/null 2>&1; rc=$?
    ok "$([ $rc -eq 0 ] && jq -r '.hooks.Stop[0].hooks[0].command' "$cfg/settings.json" | grep -q "/rustyisland/claude'$" && echo yes)" "without --dir the folder is the Windows user's %APPDATA%\\rustyisland\\claude"
else
    echo "     (not in WSL: the two checks with Windows paths are skipped)"
fi

echo "== $pass passed, $fail failed"
[ "$fail" -eq 0 ]
