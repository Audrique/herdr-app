# shellcheck shell=bash
# Shared by scripts/desktop/dev and scripts/desktop/smoke. The interactive sandbox also uses
# start_display, but keeps its own persistent home and process lifecycle.

start_display() {
  local root=$1 name=$2 d
  shift 2
  mkdir -p "$root"
  if [[ -f $root/xpid ]] && kill -0 "$(cat "$root/xpid")" 2>/dev/null; then return 0; fi
  rm -f "$root/weston.log" "$root/display"
  weston --backend=headless --xwayland --socket="herdr-app-$name" --width=1400 --height=900 \
    --log="$root/weston.log" "$@" >"$root/weston.stderr" 2>&1 &
  weston_pid=$!
  echo "$weston_pid" >"$root/xpid"
  for _ in {1..50}; do
    d=$(grep -o 'xserver listening on display :[0-9]\+' "$root/weston.log" 2>/dev/null | grep -o ':[0-9]\+$' || true)
    if [[ -n $d ]]; then
      echo "$d" >"$root/display"
      export DISPLAY=$d
      return 0
    fi
    kill -0 "$weston_pid" 2>/dev/null || break
    sleep 0.1
  done
  echo "the sandbox display did not start; see $root/weston.log and $root/weston.stderr" >&2
  return 1
}

fail() { echo "$*" >&2; exit 1; }
core() { timeout -k 2 15 "$hc" "$@"; }

require() {
  local tool
  for tool in "$@"; do
    type -P "$tool" >/dev/null || fail "Missing dependency: $tool"
  done
}

isolate() {
  [[ $OSTYPE == linux* ]] || fail 'This launcher requires Linux.'
  bin=${CARGO_TARGET_DIR:-target}/debug/herdr-app
  [[ -f $bin && -x $bin ]] || fail "Build $bin first (cargo build --locked)."
  require hc jq timeout
  # In particular, never let hc (even during cleanup) use a parent terminal's
  # HC_SOCKET, HC_TERMINAL_SOCKET, HC_TERMINAL_ID, HC_SCOPE or HC_SESSION.
  unset "${!HC_@}" HERDR_APP_BENCH HERDR_SYMBOL_PIXELS HERDR_RELEASES_URL ZED_HEADLESS
  hc=$(type -P hc)
  export HERDR_CORE_DIRS=${hc%/*}
  app_pid='' weston_pid='' core_started=no browser_runtime=''
  root=$(mktemp -d /var/tmp/herdr-app-XXXXXXXXXX)
  trap cleanup EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  name=${root##*-}
  export HOME=$root/home XDG_RUNTIME_DIR=$root/run XDG_CONFIG_HOME=$root/config
  export XDG_STATE_HOME=$root/state XDG_DATA_HOME=$root/data XDG_CACHE_HOME=$root/cache
  export HERDR_APP_HOME=$root/app HC_SESSION=herdr-app-$name
  export HERDR_APP_NO_UPDATE=1 HERDR_APP_NO_SOUND=1 HERDR_TELEMETRY=0
  mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR" "$HERDR_APP_HOME" "$XDG_CONFIG_HOME"
}

start_core() {
  [[ $(core --version) == 'hc '* ]] || fail "$hc is not Herdr Core."
  # Explicit startup takes this environment instead of probing a login shell.
  core_started=starting
  core server start >/dev/null
  core_started=yes
}

stop_child() {
  local pid=$1
  [[ -n $pid ]] || return 0
  # Only signal a job we started, never a PID read back from disk.
  if jobs -p | grep -Fxq "$pid"; then
    kill "$pid" 2>/dev/null
    for _ in {1..30}; do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    if jobs -p | grep -Fxq "$pid"; then kill -KILL "$pid" 2>/dev/null; fi
  fi
  wait "$pid" 2>/dev/null || true
}

cleanup() {
  local rc=$? addresses address log
  # The scenario's ERR handler takes screenshots; never let a failed wait
  # during teardown invoke it and interrupt cleanup of our Core or display.
  trap - ERR
  trap '' HUP INT TERM
  set +e
  stop_child "$app_pid"
  # Holders can outlive server stop. End only this fresh Core's local terminals,
  # not machine-prefixed addresses a developer may have added to the window.
  if [[ $core_started == yes ]]; then
    addresses=$(core ls --json | jq -r '.terminals[].address | select(test("^t[0-9a-z]+$"))') || rc=1
    for address in $addresses; do core kill "$address" >/dev/null || rc=1; done
  fi
  if [[ $core_started != no ]]; then core server stop >/dev/null || rc=1; fi
  stop_child "$weston_pid"
  if [[ -n $browser_runtime ]]; then rm -rf -- "$browser_runtime" || rc=1; fi
  if (( rc != 0 )); then
    for log in "$root"/{app.log,weston.stderr,weston.log} "$root"/state/herdr-core/*/core.log; do
      if [[ -s $log ]]; then tail -v -n 60 "$log" >&2; fi
    done
  fi
  rm -rf -- "$root" || rc=1
  exit "$rc"
}
