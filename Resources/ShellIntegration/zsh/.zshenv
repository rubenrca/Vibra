# Used only for the initial interactive login shell in a Vibra pane. Restore
# ZDOTDIR before the user's startup files, history, or child shells consult it.
if (( ${+VIBRA_ORIGINAL_ZDOTDIR} )); then
  export ZDOTDIR="$VIBRA_ORIGINAL_ZDOTDIR"
  unset VIBRA_ORIGINAL_ZDOTDIR
else
  unset ZDOTDIR
fi
if [[ -r "${ZDOTDIR-$HOME}/.zshenv" ]]; then
  builtin source "${ZDOTDIR-$HOME}/.zshenv"
fi

# A shared Codex background server runs hooks in its own environment, which
# can belong to a different terminal. Keep interactive local sessions here.
# The original executable, arguments, shell configuration and history stay intact.
if [[ -o interactive && $TERM_PROGRAM == Vibra ]] && (( ! ${+functions[codex]} && ! ${+aliases[codex]} )); then
  function codex {
    emulate -L zsh
    if [[ ! -t 0 || ! -t 1 || $TERM_PROGRAM != Vibra || -z $VIBRA_PANE_ID ||
          $VIBRA_PANE_ID != $VIBRA_SESSION_ID || -n $VIBRA_CHAT ||
          ! -x $HOME/.vibra/agent-hooks/vibra-codex.sh ]]; then
      command codex "$@"
      return $?
    fi
    local _vibra_arg
    for _vibra_arg in "$@"; do
      case "$_vibra_arg" in
        --) break ;;
        --no-daemon|--remote|--remote=*|--remote-auth-token-env*|--version|-V|--help|-h|\
        agents|exec|e|review|app|app-server|remote-control|login|logout|mcp|mcp-server|\
        completion|sandbox|debug|apply|a|cloud|features|help|update|plugin|stdio-to-uds|execpolicy|\
        doctor|queue|archive|unarchive|delete|migrate-rollouts|migrate-nfs-db|exec-server)
          command codex "$@"
          return $? ;;
      esac
    done
    if [[ "$(command codex --help 2>/dev/null)" == *--no-daemon* ]]; then
      command codex --no-daemon "$@"
    else
      command codex "$@"
    fi
  }
fi
