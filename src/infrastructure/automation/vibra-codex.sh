#!/bin/sh
# Managed by Vibra. Never fail a Codex hook: PermissionRequest treats errors as policy input.
[ -n "$VIBRA_CLI" ] && [ -n "$VIBRA_AUTOMATION_SOCKET" ] && [ -n "$VIBRA_PANE_ID" ] || exit 0
case "$1" in
  session-start|prompt)
    # Older Vibra processes may print activity metadata. Only return hook JSON.
    reply=$("$VIBRA_CLI" +agent hook codex "$1" 2>/dev/null)
    case "$reply" in
      '{"hookSpecificOutput":'*) printf '%s\n' "$reply" ;;
    esac
    ;;
  *) "$VIBRA_CLI" +agent hook codex "$1" >/dev/null 2>&1 || true ;;
esac
exit 0
