#!/bin/sh
# Registers rustyisland's Claude Code hook (state.sh) in Claude Code's settings.json, or takes it out again.
#
#     install.sh                 install, or update an earlier install
#     install.sh --remove        take the hook out again
#     install.sh --dir <folder>  the island's claude folder, when it is not %APPDATA%\rustyisland\claude
#                                (a portable rustyfiles); a Windows path or a WSL path
#
# Run it where Claude Code runs: inside WSL for the sessions there. Other hooks in the settings stay as they are; only
# the entries that run this hook are added, replaced or removed. The settings as they were are kept beside the file.
# The hook has 5 seconds for each event, and an hour for a permission request, which it may wait on for the island's
# answer. Beside them, when a tool starts and when a batch ends, it runs once more to show what is at work, and Claude
# Code does not wait for that.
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
        sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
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

# single quotes around each path, for the shell that runs the command
quoted() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
command=
[ -n "$remove" ] || command="$(quoted "$hook") $(quoted "$dir")"

jq --arg mark "$mark" --arg command "$command" '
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
        | add("Interrupt")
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
    cp -p "$settings" "$before"
    chmod --reference="$settings" "$new" 2>/dev/null || true
    mv -f "$new" "$settings"
    echo "changed $settings (as it was: $before)"
fi
if [ -n "$remove" ]; then
    echo "the hook is removed"
else
    echo "the hook is $hook"
    if [ -d "$dir" ]; then
        echo "it writes to $dir"
    else
        echo "it will write to $dir once the island has made that folder; until then it does nothing"
    fi
fi
