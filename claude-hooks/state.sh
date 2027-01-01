#!/bin/sh
# Claude Code hook for rustyisland's claude-integration: keeps one small file per session that says what the session
# is doing, in the folder the island watches. The file format is in docs/claude-integration.md.
#
# Claude Code runs it for the events install.sh registers, with the event as JSON on stdin:
#     state.sh <folder>
# and the session's own shell runs it before each Bash command, through a line this hook adds to the session's env file:
#     state.sh --running <session id> <what the shell was started with>
#
# It prints nothing and always exits 0, so it can never block or fail a session. Most calls change nothing (one comes
# with every tool call): those end after the first 4 kB of the event and a few lines kept in memory. Only a change of
# state starts jq, and the write to the Windows drive, which is slow from WSL, is left to the background.

nl='
'
if [ "$1" = --running ]; then
    dir='' id=$2 started=$3 event=Running tool='' source=''
else
    dir=$1 event=''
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

# What this hook last wrote for the session, kept in memory (tmpfs): the state, when, the number of the write, the tool
# that waits for permission, the detail, the prompt the session works on, the file as written, for a Bash command that
# waits its letters and digits, and the folder.
if [ -n "$XDG_RUNTIME_DIR" ]; then
    run=$XDG_RUNTIME_DIR/rustyisland-claude
else
    run=/dev/shm/rustyisland-claude-${USER:-user}
fi
mark=$run/$id
old_state='' old_at=0 seq=0 old_tool='' old_detail='' prompt='' old_json='' old_key='' old_dir=''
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
    } <"$mark"
fi
# seconds since the boot: a clock that needs no `date`
IFS=. read -r now _ </proc/uptime
case $old_at in '' | *[!0-9]*) old_at=0 ;; esac
case $seq in '' | *[!0-9]*) seq=0 ;; esac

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
    # the file as it was, back at work on the prompt
    json=$(printf '%s' "$old_json" | jq -c --arg detail "$prompt" '.state = "working" | .detail = $detail' 2>/dev/null) || exit 0
    [ -n "$json" ] || exit 0
    detail=$prompt
else
    command -v jq >/dev/null 2>&1 || exit 0
    # Five lines: the tool call in words, the detail of the new state, a waiting command's letters and digits, whether
    # a finished batch held the call that waits, the file.
    out=$(event_json | jq -r \
        --arg state "$state" \
        --arg source "${WSL_DISTRO_NAME:+wsl:$WSL_DISTRO_NAME}" \
        --arg project "${CLAUDE_PROJECT_DIR:-}" \
        --arg prompt "$prompt" \
        --arg was "$old_state" \
        --arg waits "$old_detail" '
        def line: gsub("[[:cntrl:]]+"; " ") | gsub("  +"; " ") | sub("^ "; "") | sub(" $"; "")
            | if length > 240 then .[0:239] + "…" else . end;
        def first: [splits("\n") | select(test("[[:alnum:]]")) | select(test("^ *#") | not)][0] // ""
            | sub("^[>*` -]+"; "") | gsub("\\*\\*|`"; "");
        def tool:
            (.tool_input // {}) as $i
            | (if (.tool_name // "") == "Bash" then $i.command
               else $i.file_path // $i.notebook_path // $i.url // $i.query // $i.pattern // $i.description // $i.skill
                    // $i.plan // "" end) as $what
            | (.tool_name // "") + (if ($what | type) == "string" and $what != "" then ": " + $what else "" end);
        (tool | line) as $tool
        | (if .hook_event_name == "UserPromptSubmit" then (.prompt // "" | tostring | first)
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
        | $tool, $detail, $key, $in_batch,
          ({v: 1, session_id, state: $state, project: ($cwd | sub("/+$"; "") | split("/") | last // ""), cwd: $cwd,
            detail: $detail, source: (if $source != "" then $source else "linux" end)} | tojson)
        ' 2>/dev/null) || exit 0
    this_tool=${out%%"$nl"*}
    out=${out#*"$nl"}
    detail=${out%%"$nl"*}
    out=${out#*"$nl"}
    key=${out%%"$nl"*}
    out=${out#*"$nl"}
    in_batch=${out%%"$nl"*}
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

[ -d "$run" ] || mkdir -m 700 "$run" 2>/dev/null || exit 0
# renamed into place: another event of the session may be reading it right now
printf '%s\n' "$state" "$now" "$seq" "$tool" "$detail" "$prompt" "$json" "$key" "$dir" >"$mark.$$" 2>/dev/null || exit 0
mv -f "$mark.$$" "$mark" 2>/dev/null || exit 0

# To the Windows drive, in the background and one writer at a time. A writer that finds a later write's number in the
# memory file steps back: that write has its own writer, and the last state must be the one that stays.
(
    exec 9>"$mark.lock" || exit 0
    flock 9 2>/dev/null
    [ -f "$mark" ] || exit 0
    { IFS= read -r _; IFS= read -r _; IFS= read -r latest; } <"$mark"
    case $latest in '' | *[!0-9]*) latest=0 ;; esac
    [ "$latest" -gt "$seq" ] && exit 0
    if [ "$state" = gone ]; then
        rm -f "$dir/$id.json" "$mark" "$mark.lock"
    elif [ -d "$dir" ]; then
        # only where the island has made its folder: without the island nothing is written on the Windows side
        tmp=$dir/$id.$$.tmp
        printf '%s' "$json" >"$tmp" && { mv -f "$tmp" "$dir/$id.json" || { sleep 0.2 && mv -f "$tmp" "$dir/$id.json"; } || rm -f "$tmp"; }
    fi
) </dev/null >/dev/null 2>&1 &
exit 0
