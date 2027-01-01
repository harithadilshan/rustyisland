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
unset CLAUDE_PROJECT_DIR CLAUDE_ENV_FILE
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

# ---- the installer, each time with a config folder of its own ----
ours='any(.hooks[]?; (.command // "") | contains("rustyisland-state.sh"))'
same() { [ "$(jq -S -c . "$1")" = "$(jq -S -c . "$2")" ]; }
# the settings without our entries, to compare with what was there before
without_ours() { jq -S -c "if .hooks then .hooks |= (with_entries(.value |= map(select($ours | not)) | select(.value | length > 0))) else . end | if .hooks == {} then del(.hooks) else . end" "$1"; }
count_ours() { jq -r "[.hooks[][] | select($ours)] | length" "$1"; }
inst() { CLAUDE_CONFIG_DIR=$cfg sh "$here/install.sh" "$@" </dev/null; }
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
if [ -f "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json" ]; then
    cp "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json" "$work/own.json"
    cp "$work/own.json" "$cfg/settings.json"
    inst --dir "$out" >/dev/null 2>&1; rc=$?
    ok "$([ $rc -eq 0 ] && [ "$(count_ours "$cfg/settings.json")" = 12 ] && echo yes)" "install: 12 entries of ours"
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

echo "== the installer: settings of other kinds"
cfg=$work/c3
inst --dir "$work/old-island" >/dev/null 2>&1
inst --dir "$out" >/dev/null 2>&1
ok "$([ "$(count_ours "$cfg/settings.json")" = 12 ] && ! grep -q old-island "$cfg/settings.json" && echo yes)" "an older install with another folder is replaced"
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
ok "$([ "$(jq -r '.hooks.PreToolUse | length' "$cfg/settings.json")" = 2 ] && [ "$(jq -r '.hooks.PreToolUse[0].hooks[0].command' "$cfg/settings.json")" = my-guard ] && [ "$(jq -c 'keys_unsorted' "$cfg/settings.json")" = '["model","hooks","permissions"]' ] && echo yes)" "other hooks stay first, the other settings keep their order"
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
ok "$([ -L "$cfg/settings.json" ] && [ "$(count_ours "$work/dotfiles/claude-settings.json")" = 12 ] && echo yes)" "settings.json that is a link stays a link"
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
