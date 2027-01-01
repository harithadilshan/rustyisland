#!/bin/sh
# Claude Code hook for rustyisland's claude-integration: keeps one small file per session that says what the session
# is doing, in the folder the island watches. The file format is in docs/claude-integration.md.
#
# Claude Code runs it for the events install.sh registers, with the event as JSON on stdin:
#     state.sh <folder>
# a second time, without waiting for it, when a tool starts and when a batch of them ends, to show what is at work:
#     state.sh <folder> --activity
# and the session's own shell runs it before each Bash command, through a line this hook adds to the session's env file:
#     state.sh --running <session id> <what the shell was started with>
#
# It always exits 0, so it can never block or fail a session, and it prints nothing, with one exception: where the
# island offers to answer permission requests, and it did, the decision is printed for Claude Code. Most calls change
# nothing (one comes with every tool call): those end after the first 4 kB of the event and a few lines kept in memory.
# Only a change of state starts jq, and the write to the Windows drive, which is slow from WSL, is left to the
# background.

nl='
'
activity=
if [ "$1" = --running ]; then
    dir='' id=$2 started=$3 event=Running tool='' source=''
else
    dir=$1 event=''
    [ "${2:-}" != --activity ] || activity=1
    [ -n "$dir" ] || exit 0
fi

whole=
# The whole event for jq: what was read of it, then the rest.
event_json() {
    printf '%s' "$input"
    [ -n "$whole" ] || cat
}
# A string field of the event. Enough for ids and names, which hold nothing that JSON escapes; what does (commands,
# questions, answers) is left to jq.
field() {
    case $fields in
    *"\"$1\":\""*) v=${fields#*"\"$1\":\""} v=${v%%\"*} ;;
    *"\"$1\": \""*) v=${fields#*"\"$1\": \""} v=${v%%\"*} ;;
    *) v= ;;
    esac
}
if [ -z "$event" ]; then
    # Claude Code's own fields come first in an event; a tool's input and output, which can be megabytes, follow them.
    input=$(head -c 4096) || exit 0
    fields=${input%%\"tool_input\":*}
    field session_id
    id=$v
    field hook_event_name
    event=$v
    field tool_name
    tool=$v
    field source
    source=$v
    case $event in PreToolUse | PostToolUse | PostToolUseFailure | PermissionRequest | PermissionDenied) [ -n "$tool" ] || event= ;; esac
    if [ -z "$id" ] || [ -z "$event" ]; then
        # Not where they were expected (another order, or very long paths in front of them): jq finds them in the whole.
        command -v jq >/dev/null 2>&1 || exit 0
        input=$input$(cat)
        whole=1
        out=$(printf '%s' "$input" | jq -r '.session_id // "", .hook_event_name // "", .tool_name // "", .source // ""' 2>/dev/null) || exit 0
        id=${out%%"$nl"*} out=${out#*"$nl"}
        event=${out%%"$nl"*} out=${out#*"$nl"}
        tool=${out%%"$nl"*} source=${out#*"$nl"}
    fi
fi
# the id becomes a file name
case $id in '' | *[!A-Za-z0-9._-]*) exit 0 ;; esac

if [ -n "$XDG_RUNTIME_DIR" ]; then
    run=$XDG_RUNTIME_DIR/rustyisland-claude
else
    run=/dev/shm/rustyisland-claude-${USER:-user}
fi
mark=$run/$id
# What a tool call works on, and the first line of it that says something, for the tool that is at work.
# shellcheck disable=SC2016  # jq's variables, not the shell's
what='def what:
    (.tool_input // {}) as $i
    | (if (.tool_name // "") == "Bash" then $i.command
       else $i.file_path // $i.notebook_path // $i.url // $i.query // $i.pattern // $i.description // $i.skill
            // $i.plan // "" end)
    | if type == "string" then . else "" end;'
brief='def brief: [splits("\r?\n") | select(test("[^[:space:]]"))][0] // "" | .[0:200];'

# ---- What the session works on, which nothing waits for. ----
# A weak write of the state file: the file as normal mode last wrote it, with the tool that has started or without the
# one whose batch has ended. The memory file is only read. It is safe beside the state machine below because it is made
# from what the memory holds now, under the writers' lock, and only while that says working: a normal write that follows
# puts its own file in place when its writer gets the lock. So a late one can never bring an older state back, and never
# hide a state that waits.
if [ -n "$activity" ]; then
    case $event in
    PreToolUse) [ "$tool" != AskUserQuestion ] || exit 0 ;;
    PostToolBatch) ;;
    *) exit 0 ;;
    esac
    [ -d "$dir" ] && [ -r "$mark" ] && command -v jq >/dev/null 2>&1 || exit 0
    exec 9>"$mark.lock" || exit 0
    flock 9 2>/dev/null || exit 0
    # the session may have ended while the lock was waited for, and its lock file must not stay behind
    [ -r "$mark" ] || { rm -f "${mark:?}.lock"; exit 0; }
    {
        IFS= read -r state
        for _ in 2 3 4 5 6; do IFS= read -r _; done
        IFS= read -r json
        for _ in 8 9 10 11; do IFS= read -r _; done
        IFS= read -r turn
    } <"$mark"
    [ "$state" = working ] && [ -n "$json" ] || exit 0
    IFS=. read -r now _ </proc/uptime
    elapsed=
    case $turn in '' | *[!0-9]*) ;; *) elapsed=$((now - turn)) ;; esac
    # shellcheck disable=SC2016  # jq's variable
    timed='if $elapsed != "" then .elapsed = ($elapsed | tonumber) else . end'
    if [ "$event" = PreToolUse ]; then
        json=$(event_json | jq -c --arg old "$json" --arg elapsed "$elapsed" "$what $brief"'
            {tool: .tool_name, target: (what | brief)} as $at
            | $old | fromjson | del(.tool, .target) | . + ($at | with_entries(select(.value != ""))) | '"$timed" 2>/dev/null) || exit 0
    else
        # the results of a batch, which can be large, are not needed
        json=$(printf '%s' "$json" | jq -c --arg elapsed "$elapsed" "del(.tool, .target) | $timed" 2>/dev/null) || exit 0
    fi
    [ -n "$json" ] || exit 0
    tmp=$dir/$id.$$.tmp
    printf '%s' "$json" >"$tmp" && { mv -f "$tmp" "$dir/$id.json" || { sleep 0.2 && mv -f "$tmp" "$dir/$id.json"; } || rm -f "${tmp:?}"; }
    exit 0
fi

# How much of the user's plan is used. Claude Code keeps a copy of the figures in its own config file, which is large
# and not documented: on any doubt nothing is written, and what was written before stays. Only the figures leave that
# file, and they go into one of their own for each source.
usage() {
    [ -d "$dir" ] && command -v jq >/dev/null 2>&1 || exit 0
    config=${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json
    [ -f "$config" ] && [ -r "$config" ] || exit 0
    # shellcheck disable=SC2016  # jq's variables, not the shell's
    figures=$(jq -c '
        def window:
            objects
            | (if (.utilization_precise | type) == "number" then .utilization_precise else .utilization end) as $used
            | select($used | type == "number")
            | {used: $used} + (if (.resets_at | type) == "string" then {resets: .resets_at} else {} end);
        .cachedUsageUtilization | objects
        | select(.fetchedAtMs | type == "number")
        | (.fetchedAtMs / 1000 | floor) as $fetched
        | .utilization | objects
        | ([.five_hour | window | {five_hour: .}] + [.seven_day | window | {week: .}] | add) as $windows
        | select($windows != null)
        | {v: 1, fetched: $fetched} + $windows' "$config" 2>/dev/null) || exit 0
    [ -n "$figures" ] || exit 0
    name=linux
    [ -z "${WSL_DISTRO_NAME:-}" ] || name=$(printf '%s' "wsl:$WSL_DISTRO_NAME" | tr -c 'A-Za-z0-9._-' '-')
    file=$dir/usage/$name.json
    had=
    { IFS= read -r had; } 2>/dev/null <"$file"
    [ "$had" != "$figures" ] || exit 0
    [ -d "$dir/usage" ] || mkdir "$dir/usage" 2>/dev/null || [ -d "$dir/usage" ] || exit 0
    tmp=$dir/usage/$name.$$.tmp
    printf '%s' "$figures" >"$tmp" && { mv -f "$tmp" "$file" || { sleep 0.2 && mv -f "$tmp" "$file"; } || rm -f "${tmp:?}"; }
}
# when a session starts and when a turn ends, in the background: nothing waits for it
case $event in
SessionStart | Stop) ( usage ) </dev/null >/dev/null 2>&1 & ;;
esac

case $event in
SessionStart)
    # Claude Code has no event for "the user allowed it". What it has is the session's env file, which the session's
    # shell runs before each Bash command: one line there calls this hook when a command starts.
    if [ -n "${CLAUDE_ENV_FILE:-}" ]; then
        quoted() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
        call="$(quoted "$0") --running $id"
        # shellcheck disable=SC2016  # the shell that runs the line fills these in, not this one
        grep -qsF -- "$call" "$CLAUDE_ENV_FILE" ||
            printf '{ %s "${BASH_EXECUTION_STRING-${ZSH_EXECUTION_STRING-}}" </dev/null >/dev/null 2>&1 || :; }\n' "$call" >>"$CLAUDE_ENV_FILE" 2>/dev/null
    fi
    # compacting in the middle of the work is not a new start
    [ "$source" = compact ] && exit 0
    state=idle
    ;;
UserPromptSubmit) state=working ;;
PermissionRequest)
    [ "$tool" = AskUserQuestion ] && exit 0
    state=waiting_permission
    ;;
PreToolUse)
    [ "$tool" = AskUserQuestion ] || exit 0
    state=waiting_question
    ;;
PostToolUse | PostToolUseFailure | PostToolBatch | PermissionDenied | Running) state=working ;;
Stop | StopFailure) state='done' ;;
Interrupt) state=idle ;;
SessionEnd) state=gone ;;
*) exit 0 ;;
esac

# What this hook last wrote for the session, kept in memory (tmpfs), a line each: the state, when, the number of the
# write, the tool that waits for permission, the detail, the prompt the session works on, the file as written, for a
# Bash command that waits its letters and digits, the folder, the id of a request the island may answer, the model last
# seen, when the turn's prompt came, and the context last counted (used, size).
old_state='' old_at=0 seq=0 old_tool='' old_detail='' prompt='' old_json='' old_key='' old_dir='' model=''
turn='' context=''
if [ -r "$mark" ]; then
    {
        IFS= read -r old_state
        IFS= read -r old_at
        IFS= read -r seq
        IFS= read -r old_tool
        IFS= read -r old_detail
        IFS= read -r prompt
        IFS= read -r old_json
        IFS= read -r old_key
        IFS= read -r old_dir
        IFS= read -r _
        IFS= read -r model
        IFS= read -r turn
        IFS= read -r context
    } <"$mark"
fi
# seconds since the boot: a clock that needs no `date`
IFS=. read -r now _ </proc/uptime
case $old_at in '' | *[!0-9]*) old_at=0 ;; esac
case $seq in '' | *[!0-9]*) seq=0 ;; esac
case $turn in *[!0-9]*) turn= ;; esac
case $event in
UserPromptSubmit) turn=$now ;;
# a session that has just started, or was interrupted, is in no turn
SessionStart | Interrupt) turn= ;;
esac
elapsed=
[ -z "$turn" ] || elapsed=$((now - turn))
ask=

# Claude Code's own file about the running session, which is not documented: whatever is not there is left out.
case ${CLAUDE_PID:-} in
'' | *[!0-9]*) about= ;;
*) about=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/sessions/$CLAUDE_PID.json ;;
esac


# The memory file, renamed into place: another event of the session may be reading it right now.
remember() {
    [ -d "$run" ] || mkdir -m 700 "$run" 2>/dev/null || return 1
    printf '%s\n' "$state" "$now" "$seq" "$tool" "$detail" "$prompt" "$json" "$key" "$dir" "$ask" "$model" \
        "$turn" "$context" >"$mark.$$" 2>/dev/null || return 1
    mv -f "$mark.$$" "$mark" 2>/dev/null
}

# To the Windows drive, one writer at a time. A writer that finds a later write's number in the memory file steps back:
# that write has its own writer, and the last state must be the one that stays. Always in a subshell of its own, which
# gives the lock back when it ends.
publish() {
    exec 9>"$mark.lock" || exit 0
    flock 9 2>/dev/null
    [ -f "$mark" ] || exit 0
    { IFS= read -r _; IFS= read -r _; IFS= read -r latest; } <"$mark"
    case $latest in '' | *[!0-9]*) latest=0 ;; esac
    [ "$latest" -gt "$seq" ] && exit 0
    if [ "$state" = gone ]; then
        rm -f "${dir:?}/${id:?}.json" "${mark:?}" "${mark:?}.lock"
    elif [ -d "$dir" ]; then
        # only where the island has made its folder: without the island nothing is written on the Windows side
        tmp=$dir/$id.$$.tmp
        printf '%s' "$json" >"$tmp" && { mv -f "$tmp" "$dir/$id.json" || { sleep 0.2 && mv -f "$tmp" "$dir/$id.json"; } || rm -f "${tmp:?}"; }
    fi
}

# The file $1 back at work on the prompt, with nothing left to answer. $2 is "yes" when the tool that waited now runs.
at_work() {
    printf '%s' "$1" | jq -c --arg detail "$prompt" --arg runs "$2" --arg elapsed "$elapsed" "$brief"'
        del(.ask, .ask_wait)
        | if $runs != "yes" then del(.tool, .target) elif .target then .target |= brief else . end
        | .state = "working" | .detail = $detail
        | if $elapsed != "" then .elapsed = ($elapsed | tonumber) else . end' 2>/dev/null
}
if [ "$event" = Running ]; then
    # Only the start of the command that waits says that it was allowed; another one may start meanwhile (a subagent's).
    # Claude Code starts a command as  … eval '<command>' < /dev/null && pwd -P >| <file>  and the command is looked
    # for in exactly that place, by its letters and digits, which no quoting changes. If a later Claude Code starts
    # commands in another way, nothing is found and the session waits until the command has finished.
    [ "$old_state" = waiting_permission ] && [ "$old_tool" = Bash ] && [ -n "$old_key" ] && [ -n "$old_dir" ] || exit 0
    dir=$old_dir
    case ${#old_key} in 200) want=eval$old_key ;; *) want=eval${old_key}devnullpwd ;; esac
    case $(printf '%s' "$started" | tr -cd 'A-Za-z0-9') in *"$want"*) ;; *) exit 0 ;; esac
elif [ "$state" = working ] && [ "$event" != UserPromptSubmit ]; then
    case $old_state in
    working)
        # Nothing new. Written again every ten minutes all the same, so that long work does not look abandoned.
        [ $((now - old_at)) -lt 600 ] && exit 0
        ;;
    waiting_permission)
        # Another tool has finished (one of the same batch, or a subagent's); the one that waits still waits.
        case $event in PostToolUse | PostToolUseFailure | PermissionDenied) [ "$tool" = "$old_tool" ] || exit 0 ;; esac
        ;;
    waiting_question)
        case $event in PostToolUse | PostToolUseFailure | PermissionDenied) [ "$tool" = AskUserQuestion ] || exit 0 ;; esac
        ;;
    esac
fi

seq=$((seq + 1))
key=
if [ "$state" = gone ]; then
    json=
    detail=
elif [ "$event" = Running ]; then
    command -v jq >/dev/null 2>&1 || exit 0
    # the file as it was, back at work on the prompt; the command that waited is the one that runs
    json=$(at_work "$old_json" yes) || exit 0
    [ -n "$json" ] || exit 0
    detail=$prompt
else
    command -v jq >/dev/null 2>&1 || exit 0
    # the program the session runs in
    case ${CLAUDE_CODE_ENTRYPOINT:-} in
    claude-vscode) host=vscode ;;
    claude-desktop) host=desktop ;;
    cli) if [ "${TERM_PROGRAM:-}" = vscode ]; then host=vscode; else host=terminal; fi ;;
    *) host= ;;
    esac
    # Whether the island may answer this request: it has made the folder for answers, and the session is hosted by a
    # program that shows its own prompt meanwhile and drops it when a hook decides. Whether a terminal does is not
    # known, so not there.
    if [ "$state" = waiting_permission ] && [ -d "$dir/answers" ]; then
        case ${CLAUDE_CODE_ENTRYPOINT:-} in
        claude-vscode | claude-desktop | sdk-*)
            ask=$(od -An -N16 -tx1 /dev/urandom 2>/dev/null | tr -d ' \n')
            case $ask in *[!0-9a-f]*) ask= ;; esac
            [ ${#ask} -eq 32 ] || ask=
            ;;
        esac
    fi
    # How full the context is, from the last count in the transcript. Its format is not documented: on any doubt, none.
    used=
    if [ "$event" = Stop ]; then
        field transcript_path
        if [ -f "$v" ] && [ -r "$v" ]; then
            used=$(tail -c 131072 "$v" 2>/dev/null | grep -a -F '"usage"' | tail -n 1 | jq -r '
                .message.usage | select((.input_tokens | type) == "number")
                | .input_tokens + (.cache_read_input_tokens // 0) + (.cache_creation_input_tokens // 0)' 2>/dev/null) || used=
            case $used in *[!0-9]*) used= ;; esac
        fi
    fi
    session_file=/dev/null
    [ -n "$about" ] && [ -f "$about" ] && [ -r "$about" ] && session_file=$about
    # Claude Code also submits prompts of its own, the result of a background task for one, and those start with a tag
    # like <task-notification>. Such a turn is a turn like any other, but it is not what the user asked for: the session
    # goes on being described by the last prompt that was.
    # Seven lines: the tool call in words, the detail of the new state, a waiting command's letters and digits, whether
    # a finished batch held the call that waits, the model, the context, the file. The session's file is read as text:
    # one that is half written must not cost the write.
    out=$(event_json | jq -r \
        --arg state "$state" \
        --arg source "${WSL_DISTRO_NAME:+wsl:$WSL_DISTRO_NAME}" \
        --arg project "${CLAUDE_PROJECT_DIR:-}" \
        --arg prompt "$prompt" \
        --arg was "$old_state" \
        --arg waits "$old_detail" \
        --arg host "$host" \
        --rawfile about "$session_file" \
        --arg model "$model" \
        --arg elapsed "$elapsed" \
        --arg used "$used" \
        --arg context "$context" \
        --arg ask "$ask" \
        "$what"'
        def line: gsub("[[:cntrl:]]+"; " ") | gsub("  +"; " ") | sub("^ "; "") | sub(" $"; "")
            | if length > 240 then .[0:239] + "…" else . end;
        def first: [splits("\n") | select(test("[[:alnum:]]")) | select(test("^ *#") | not)][0] // ""
            | sub("^[>*` -]+"; "") | gsub("\\*\\*|`"; "");
        def tool: what as $what | (.tool_name // "") + (if $what != "" then ": " + $what else "" end);
        (tool | line) as $tool
        | (if .hook_event_name == "UserPromptSubmit" and (.prompt // "" | tostring | test("\\A\\s*<[a-z0-9-]+>") | not) then (.prompt // "" | tostring | first)
           elif $state == "working" then $prompt
           elif $state == "waiting_permission" then $tool
           elif $state == "waiting_question" then (.tool_input.questions[0].question // "" | tostring)
           elif .hook_event_name == "StopFailure" then (.error // "error" | tostring)
           elif $state == "done" then (.last_assistant_message // "" | tostring | first)
           else "" end | line) as $detail
        | (if $state == "waiting_permission" and .tool_name == "Bash"
           then (.tool_input.command // "" | tostring | gsub("[^A-Za-z0-9]"; "") | .[0:200]) else "" end) as $key
        | (if $was == "waiting_question" then any(.tool_calls[]?; .tool_name == "AskUserQuestion")
           else any(.tool_calls[]?; (tool | line) == $waits) end | if . then "yes" else "no" end) as $in_batch
        | (if $project != "" then $project else .cwd // "" end) as $cwd
        # a name that was only derived is the folder and two letters
        | ($about | fromjson? // {} | if type == "object" then . else {} end) as $session
        | (if $session.sessionId == .session_id and $session.nameSource != "derived"
           then ($session.name | if type == "string" then line else "" end) else "" end) as $title
        | (if (.model | type) == "string" and .model != "" then .model else $model end | line) as $model
        | (.permission_mode | if type == "string" then . else "" end) as $mode
        # the tool that waits, whole
        | (if $state == "waiting_permission"
           then {tool: .tool_name, target: (what | .[0:2000])}
                | with_entries(select((.value | type) == "string" and .value != ""))
           else {} end) as $at
        | (if $state == "waiting_question"
           then [.tool_input.questions[0].options[]?.label? | strings | line] | .[0:6] else [] end) as $options
        | (if .hook_event_name == "Stop" then
               (.context_window.context_window_size? // null) as $size
               | if $used != "" and ($size | type) == "number" and $size > 0 then "\($used) \($size)" else "" end
           else $context end) as $context
        | ($context | split(" ") | map(tonumber? // empty)) as $counted
        | $tool, $detail, $key, $in_batch, $model, $context,
          ({v: 1, session_id, state: $state, project: ($cwd | sub("/+$"; "") | split("/") | last // ""), cwd: $cwd,
            detail: $detail, source: (if $source != "" then $source else "linux" end)}
           + (if $host != "" then {host: $host} else {} end)
           + (if $title != "" then {title: $title} else {} end)
           + (if $model != "" then {model: $model} else {} end)
           + (if $mode != "" then {mode: $mode} else {} end)
           + $at
           + (if ($options | length) > 0 then {options: $options} else {} end)
           + (if $elapsed != "" then {elapsed: ($elapsed | tonumber)} else {} end)
           + (if ($counted | length) == 2 then {context_used: $counted[0], context_size: $counted[1]} else {} end)
           + (if $ask != "" then {ask: $ask, ask_wait: 3600} else {} end)
           | tojson)
        ' 2>/dev/null) || exit 0
    this_tool=${out%%"$nl"*}
    out=${out#*"$nl"}
    detail=${out%%"$nl"*}
    out=${out#*"$nl"}
    key=${out%%"$nl"*}
    out=${out#*"$nl"}
    in_batch=${out%%"$nl"*}
    out=${out#*"$nl"}
    model=${out%%"$nl"*}
    out=${out#*"$nl"}
    context=${out%%"$nl"*}
    json=${out#*"$nl"}
    [ -n "$json" ] || exit 0
    # Something has finished or was refused, but not the call that waits.
    case $old_state:$event in
    waiting_permission:PostToolUse | waiting_permission:PostToolUseFailure | waiting_permission:PermissionDenied)
        [ "$this_tool" = "$old_detail" ] || exit 0
        ;;
    waiting_*:PostToolBatch) [ "$in_batch" = yes ] || exit 0 ;;
    esac
    [ "$event" = UserPromptSubmit ] && prompt=$detail
fi
[ "$state" = waiting_permission ] || tool=

if [ -z "$ask" ]; then
    remember || exit 0
    ( publish ) </dev/null >/dev/null 2>&1 &
    exit 0
fi

# ---- The island may answer this request. ----
# The program that hosts the session shows its prompt at the same time, and does not stop this hook when it is answered
# there. So the hook waits for the island's answer and watches for every sign that it is no longer wanted.
answers=$dir/answers
tidy() { rm -f "${answers:?}/${ask:?}.seen" "${answers:?}/${ask:?}.json" 2>/dev/null; }
leave() {
    tidy
    exit 0
}
# the session ended
trap leave TERM INT HUP

remember || exit 0
# in the foreground: the file has to say what is asked before the island can acknowledge it
( publish ) </dev/null >/dev/null 2>&1

# Whether the memory file still holds this request: any later write of the session takes it out.
ours() {
    {
        IFS= read -r m_state
        IFS= read -r _
        IFS= read -r m_seq
        for _ in 4 5 6 7 8 9; do IFS= read -r _; done
        IFS= read -r m_ask
    } 2>/dev/null <"$mark" || return 1
    [ "$m_state" = waiting_permission ] && [ "$m_ask" = "$ask" ]
}
# Whether Claude Code says the session waits: "yes", "no", or nothing when its file does not tell. Read by the shell
# itself, several times a second.
session_waits() {
    waits=
    [ -n "$about" ] && [ -r "$about" ] || return 0
    text='' part=''
    while IFS= read -r part || [ -n "$part" ]; do text=$text$part part=''; done 2>/dev/null <"$about"
    case $text in *"\"sessionId\":\"$id\""* | *"\"sessionId\": \"$id\""*) ;; *) return 0 ;; esac
    case $text in
    *'"status":"waiting"'* | *'"status": "waiting"'*) waits=yes ;;
    *'"status":'*) waits=no ;;
    esac
}
# The state file once more, without the offer: still waiting ($1 = waiting), or back at work ($1 = yes when the tool now
# runs, no when it does not or that is not known).
settle_file() {
    IFS=. read -r now _ </proc/uptime
    [ -z "$turn" ] || elapsed=$((now - turn))
    if [ "$1" = waiting ]; then
        next=$(printf '%s' "$json" | jq -c 'del(.ask, .ask_wait)' 2>/dev/null) || return 1
    else
        next=$(at_work "$json" "$1") || return 1
    fi
    [ -n "$next" ] && ours || return 1
    json=$next seq=$((m_seq + 1)) ask_was=$ask ask=
    if [ "$1" != waiting ]; then
        state=working tool='' key='' detail=$prompt
    fi
    remember
    written=$?
    ask=$ask_was
    return $written
}
# Ends the wait when the request is no longer open.
seen_waiting=
still_wanted() {
    ours || leave
    session_waits
    case $waits in
    yes) seen_waiting=1 ;;
    no)
        # answered in the session's own window: the island must stop saying that it waits
        if [ -n "$seen_waiting" ]; then
            settle_file no && ( publish ) </dev/null >/dev/null 2>&1
            leave
        fi
        ;;
    esac
}
# Nobody will answer from the island: take the offer out of the file.
give_up() {
    settle_file waiting && ( publish ) </dev/null >/dev/null 2>&1
    leave
}

# the island says within two seconds that it has seen the request, or it is not there
tries=0
while [ ! -e "$answers/$ask.seen" ]; do
    still_wanted
    [ "$tries" -lt 20 ] || give_up
    tries=$((tries + 1))
    sleep 0.1
done

asked=$now
while :; do
    still_wanted
    if [ -e "$answers/$ask.json" ]; then
        behavior=$(jq -rs --arg id "$ask" '
            if length == 1 and (.[0] | type) == "object" and .[0].v == 1 and .[0].id == $id then .[0].behavior else empty end
            ' "$answers/$ask.json" 2>/dev/null) || behavior=
        case $behavior in
        allow) decision='{"behavior":"allow"}' runs=yes ;;
        deny) decision='{"behavior":"deny","message":"Denied in the island."}' runs=no ;;
        *) decision= ;;
        esac
        if [ -n "$decision" ]; then
            # the memory first: what Claude Code does next must find the session at work, and write after this
            if settle_file "$runs"; then
                printf '{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":%s}}\n' "$decision"
                ( publish ) </dev/null >/dev/null 2>&1 &
            fi
            leave
        fi
        rm -f "${answers:?}/${ask:?}.json" 2>/dev/null
    fi
    IFS=. read -r now _ </proc/uptime
    [ $((now - asked)) -lt 3600 ] || give_up
    if [ $((now - asked)) -lt 120 ]; then sleep 0.25; else sleep 1; fi
done
