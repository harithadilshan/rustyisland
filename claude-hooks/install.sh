#!/bin/sh
# Registers rustyisland's Claude Code hook (state.sh) in Claude Code's settings.json, or takes it out again.
#
#     install.sh                 install, or update an earlier install
#     install.sh --remove        take the hook out again
#     install.sh --dir <folder>  the island's claude folder, when it is not %APPDATA%\rustyisland\claude
#                                (a portable rustyfiles); a Windows path or a WSL path
#
# Run it where Claude Code runs: inside WSL for the sessions there. Other hooks in the settings stay as they are; only
# the entries that run this hook are added, replaced or removed. A copy from before the hook is kept beside the file.
# The hook has 5 seconds for each event, and an hour for a permission request, which it may wait on for the island's
# answer. Beside them, when a tool starts and when a batch ends, it runs once more to show what is at work, and Claude
# Code does not wait for that.
#
# One entry is not always written. Claude Code before 2.1.358 may not know the event Interrupt, and says so in a warning
# at each start that has to be confirmed, and all the Claude Code programs here read the same settings: the claude
# command and the one inside each version of the extension for Visual Studio Code. So Interrupt is registered only when
# every version found is 2.1.358 or later; run this again once they are. Without it the island goes on showing a turn
# that was interrupted as at work until the session does something else.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
config=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
settings=$config/settings.json
hook=$config/hooks/rustyisland-state.sh
# what marks an entry in the settings as ours
mark=rustyisland-state.sh
remove=
dir=
while [ $# -gt 0 ]; do
    case $1 in
    --remove) remove=1 ;;
    --dir)
        [ $# -ge 2 ] || { echo "--dir needs a folder" >&2; exit 2; }
        dir=$2
        shift
        ;;
    -h | --help)
        sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *)
        echo "unknown argument: $1 (see --help)" >&2
        exit 2
        ;;
    esac
    shift
done
command -v jq >/dev/null 2>&1 || { echo "jq is needed: sudo apt install jq" >&2; exit 1; }

if [ -z "$remove" ]; then
    case $dir in
    '')
        # the Windows user's %APPDATA%, asked from inside WSL
        for cmd in cmd.exe /mnt/c/Windows/System32/cmd.exe; do
            appdata=$(cd /mnt/c 2>/dev/null && "$cmd" /d /c 'echo %APPDATA%' </dev/null 2>/dev/null | tr -d '\r') || appdata=
            [ -n "$appdata" ] && break
        done
        [ -n "$appdata" ] && dir=$(wslpath -u "$appdata" 2>/dev/null)/rustyisland/claude
        ;;
    [A-Za-z]:[\\/]*) dir=$(wslpath -u "$dir") ;;
    esac
    case $dir in
    /*) ;;
    *)
        echo "cannot find the island's folder from here: pass it with --dir" >&2
        exit 1
        ;;
    esac
fi

# a settings file that is a link (dotfiles) is changed where it really is
[ -e "$settings" ] && settings=$(readlink -f "$settings")
before=$settings.before-rustyisland
new=$settings.rustyisland.$$
trap 'rm -f "$new"' EXIT

if [ -e "$settings" ]; then
    jq -e 'type == "object"' "$settings" >/dev/null 2>&1 || {
        echo "$settings is not a JSON object: left as it is" >&2
        exit 1
    }
elif [ -n "$remove" ]; then
    rm -f "$hook"
    echo "nothing to remove: there is no $settings"
    exit 0
else
    mkdir -p "$config"
    echo '{}' >"$settings"
fi

# The versions of Claude Code on this side, one a line. What cannot be read counts as not there.
claude_versions() {
    claude=$(command -v claude 2>/dev/null) || claude=
    # from inside WSL a claude on a Windows drive is the Windows side's, which has settings of its own
    case $claude in '' | /mnt/*) claude=$HOME/.local/bin/claude ;; esac
    {
        if [ -x "$claude" ]; then
            said=$("$claude" --version </dev/null 2>/dev/null) || said=
            printf '%s\n' "${said%%[[:space:]]*}"
        fi
        for folder in "$HOME"/.vscode-server/extensions/anthropic.claude-code-*-*; do
            [ -d "$folder" ] || continue
            folder=${folder##*/anthropic.claude-code-}
            printf '%s\n' "${folder%%-*}"
        done
    } | grep -x '[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*' || :
}
oldest_of() { sort -t. -k1,1n -k2,2n -k3,3n | head -n 1; }

# the first version that is known to have the event Interrupt
needed=2.1.358
interrupt=
left_out=
if [ -z "$remove" ]; then
    oldest=$(claude_versions | oldest_of)
    if [ -z "$oldest" ]; then
        left_out="no Claude Code was found here to ask for its version"
    elif [ "$(printf '%s\n' "$oldest" "$needed" | oldest_of)" = "$needed" ]; then
        interrupt=1
    else
        left_out="Claude Code $oldest here does not know that event"
    fi
fi

# single quotes around each path, for the shell that runs the command
quoted() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
command=
[ -n "$remove" ] || command="$(quoted "$hook") $(quoted "$dir")"

jq --arg mark "$mark" --arg command "$command" --arg interrupt "$interrupt" '
    def ours: (.command? // "") | tostring | contains($mark);
    def has_ours: any((.hooks? // [])[]?; ours);
    # our hook out of every event; a matcher group or an event that held nothing else goes with it
    def strip:
        if (.hooks? | type) != "object" then . else
            .hooks |= with_entries(
                if (.value | type) == "array" and any(.value[]; has_ours)
                then (.value |= map(if has_ours then (.hooks |= map(select(ours | not))) | select((.hooks | length) > 0) else . end))
                    | select((.value | length) > 0)
                else . end)
            | if (.hooks | length) == 0 then del(.hooks) else . end
        end;
    def group($event; $group): .hooks[$event] = (.hooks[$event] // []) + [$group];
    def run: {type: "command", command: $command, timeout: 5};
    def add($event): group($event; {hooks: [run]});
    # shows what is at work; async, so that no tool waits for it
    def activity($event): group($event; {hooks: [run + {command: ($command + " --activity"), async: true}]});
    (if has("hooks") and (.hooks | length) == 0 then "empty" else "" end) as $was
    | strip
    | if $was == "empty" and (has("hooks") | not) then .hooks = {} else . end
    | if $command == "" then . else
        add("SessionStart")
        | add("UserPromptSubmit")
        # longer than the hook waits for an answer from the island
        | group("PermissionRequest"; {hooks: [run + {timeout: 3630}]})
        | group("PreToolUse"; {matcher: "AskUserQuestion", hooks: [run]})
        | add("PostToolUse")
        | add("PostToolUseFailure")
        | add("PostToolBatch")
        | add("PermissionDenied")
        | add("Stop")
        | add("StopFailure")
        | if $interrupt == "" then . else add("Interrupt") end
        | add("SessionEnd")
        | activity("PreToolUse")
        | activity("PostToolBatch")
      end
    ' "$settings" >"$new"
[ -s "$new" ] || { echo "could not work out the new settings: $settings left as it is" >&2; exit 1; }

if [ -n "$remove" ]; then
    rm -f "$hook"
    rm -rf "${XDG_RUNTIME_DIR:-/nonexistent}/rustyisland-claude" "/dev/shm/rustyisland-claude-${USER:-user}"
else
    mkdir -p "$(dirname "$hook")"
    cp "$here/state.sh" "$hook.$$"
    chmod 755 "$hook.$$"
    mv -f "$hook.$$" "$hook"
fi

# the same settings in another layout are no change: the file is only rewritten when there is one
if [ "$(jq -S -c . "$new")" = "$(jq -S -c . "$settings")" ]; then
    echo "$settings already was as it should be"
else
    # The copy is the settings from before this hook: settings that already hold it must not take that one's place.
    # shellcheck disable=SC2016  # jq's variable, not the shell's
    held='any(.hooks | .. | objects; (.command? // "") | tostring | contains($mark))'
    if [ -e "$before" ] && jq -e --arg mark "$mark" "$held" "$settings" >/dev/null 2>&1; then
        was="as it was before the hook"
    else
        cp -p "$settings" "$before"
        was="as it was"
    fi
    chmod --reference="$settings" "$new" 2>/dev/null || true
    mv -f "$new" "$settings"
    echo "changed $settings ($was: $before)"
fi
if [ -n "$remove" ]; then
    echo "the hook is removed"
else
    echo "the hook is $hook"
    [ -z "$left_out" ] || echo "left out the entry for Interrupt: $left_out"
    if [ -d "$dir" ]; then
        echo "it writes to $dir"
    else
        echo "it will write to $dir once the island has made that folder; until then it does nothing"
    fi
fi
