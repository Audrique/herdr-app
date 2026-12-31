#!/usr/bin/env bash
# Internal driver. scripts/desktop-ui/test starts one clean process per case.
set -eEuo pipefail
source scripts/desktop/isolated.sh
source scripts/desktop-ui/input/outline.sh
source scripts/desktop-ui/input/fullscreen.sh
source scripts/desktop-ui/input/overlays.sh
source scripts/desktop-ui/input/dialogs.sh
source scripts/desktop-ui/input/keyboard.sh
source scripts/desktop-ui/utilities/focus.sh
source scripts/desktop-ui/utilities/prs.sh
source scripts/desktop-ui/utilities/prs-merge.sh
source scripts/desktop-ui/utilities/prs-cli.sh
source scripts/desktop-ui/utilities/automations.sh
source scripts/desktop-ui/utilities/artifacts.sh
source scripts/desktop-ui/browser/launcher.sh
source scripts/desktop-ui/browser/tab.sh
source scripts/desktop-ui/browser/native.sh
source scripts/desktop-ui/workspaces/close.sh
source scripts/desktop-ui/workspaces/reopen.sh
source scripts/desktop-ui/workspaces/spaces.sh
source scripts/desktop-ui/workspaces/space-forms.sh
source scripts/desktop-ui/workspaces/session-setup.sh
source scripts/desktop-ui/input/safety.sh
source scripts/desktop-ui/input/popups.sh
source scripts/desktop-ui/workspaces/upgrade.sh

[[ ! -v HOME && ! -v DISPLAY && ! -v WAYLAND_DISPLAY && ! -v WAYLAND_SOCKET && ! -v XAUTHORITY && ! -v DBUS_SESSION_BUS_ADDRESS ]] ||
  fail 'Run scripts/desktop-ui/test, not the internal driver.'
suite=$1
helpers=$PWD/scripts/desktop-ui
require Xvfb xauth python3 magick git
python3 -c 'from Xlib.ext import xtest'
umask 077
isolate
bin=$(realpath -- "$bin")
export SHELL=$BASH TMPDIR=$root HERDR_NOTES_MEDIA_DIR=$root/no-notes-media PYTHONDONTWRITEBYTECODE=1
# A terminal's interactive shell can reset PATH (e.g. /etc/bashrc on NixOS).
python=$(command -v python3)
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0
export HERDR_APP_ID=herdr-ui-$name
cd "$HOME"
if [[ $suite == spaces ]]; then
  require wt nvim
  wt config approvals list --help >/dev/null 2>&1 ||
    fail 'The Spaces suite needs wt config approvals list --format json (tested with Worktrunk 0.85.1).'
fi
mkdir "$root/bin"
export PATH="$root/bin:$PATH"
# Only the explicit Chrome tests may run the installed browser.
browsers=(xdg-settings xdg-mime gio chromium chromium-browser brave brave-browser microsoft-edge vivaldi firefox)
if [[ $suite != browser-tab ]]; then browsers+=(google-chrome-stable google-chrome); fi
for cmd in gh curl claude codex pi herdr-recap xdg-open open "${browsers[@]}"; do
  printf '#!%s\nprintf "%%s\\n" %q >> %q\nexit 97\n' "$BASH" "$cmd" "$root/unexpected-helper" >"$root/bin/$cmd"
done
chmod +x "$root"/bin/*

if [[ $2 == yes ]]; then
  evidence=$(mktemp -d "/var/tmp/herdr-ui-$suite-XXXXXXXXXX")
  echo "Screenshots and snapshots: $evidence"
else
  evidence=$root/shots
  mkdir "$evidence"
fi

app() { timeout -k 2 55 "$bin" "$@"; }
action() { app 'do' "$@"; }
status() { app status 2>/dev/null | jq -e ".errors == [] and ($1)" >/dev/null; }
shared_state() { jq -e "$1" "$HERDR_APP_HOME/shared.json" >/dev/null; }
selected() { status ".focused_pane == \"$1\""; }
whistle_pane() {
  selected "$1" && shared_state ".whistle | .mode == \"whistle\" and .onTerminal and .pane == \"$1\""
}
opened() { await status ".overlays == [\"$1\"]"; }
closed() { await status '.overlays == []'; }
live() { core get --json "$1" | jq -e '.state == "live"' >/dev/null; }
ended() { core get --json "$1" | jq -e '.state == "finished"' >/dev/null; }
await() {
  local deadline=$((SECONDS + 30))
  until "$@"; do
    if ! kill -0 "$weston_pid" ${app_pid:+"$app_pid"} 2>/dev/null || (( SECONDS >= deadline )); then
      echo "Not ready: $*" >&2
      return 1
    fi
    sleep .1
  done
}
failed() {
  trap - ERR
  # A failed jq predicate often points to status(), not the scenario that called it.
  echo "FAIL: $suite: $1" >&2
  local i
  for ((i = 1; i < ${#FUNCNAME[@]}; i++)); do
    echo "  ${FUNCNAME[i]} at ${BASH_SOURCE[i]}:${BASH_LINENO[i-1]}" >&2
  done
  if [[ $evidence == "$root/shots" ]]; then
    local saved
    saved=$(mktemp -d "/var/tmp/herdr-ui-$suite-XXXXXXXXXX")
    cp -R "$evidence/." "$saved/" || true
    evidence=$saved
    echo "Screenshots and snapshots: $evidence" >&2
  fi
  if [[ -n ${left:-} && ! -f $HOME/left.input ]]; then
    core read t1 >&2 || true
  fi
  if [[ -s $root/unexpected-helper ]]; then echo "Unexpected helper: $(<"$root/unexpected-helper")" >&2; fi
  app status | tee "$evidence/failure.status.json" >&2 || true
  jq '.whistle' "$HERDR_APP_HOME/shared.json" | tee "$evidence/failure.whistle.json" >&2 || true
  jq 'with_entries(select(.key | startswith("nix-whistle.")))' "$HERDR_APP_HOME/shared.json" >"$evidence/failure.navigation.json" || true
  app shot "$evidence/failure.png" >/dev/null || true
  exit 1
}
shot() {
  app shot "$evidence/$1.png" >/dev/null
  app status >"$evidence/$1.status.json"
  jq -e '.errors == []' "$evidence/$1.status.json" >/dev/null
  jq '.whistle' "$HERDR_APP_HOME/shared.json" >"$evidence/$1.whistle.json"
}
check_pixels() { python3 "$helpers/pixels/$1.py" "$evidence" "$root/outline-colors.json"; }

# Keep a single XTest connection to preserve pointer hover and focus.
# Wait for the server to process each batch, never
# replay input, and keep zero-delay chords in the same batch.
input_ready() {
  local reply
  IFS= read -r -t 20 reply <&"${INPUT[0]}" && [[ $reply == ok ]]
}
input() {
  printf '%s\n' "$*" >&"$input_fd"
  input_ready
}
key() { input key "$@"; }
text() { input text "$1"; }
move() { input move "$1" "$2"; }
click() { input click "$@"; }
resize() { input resize "$1" "$2"; }

argv() {
  jq -cn --arg python "$python" --arg script "$helpers/terminal.py" --arg home "$HOME" --arg side "$1" --arg text "$2" \
    '[$python, "-u", $script, $home, $side, $text]'
}
split_fixture() {
  action space.new --name 'HUD Outline Test' --folder "$HOME" --argv "$(argv left 'First pane / start here')" >/dev/null
  await status '.focused_pane != null'
  left=$(app status | jq -er .focused_pane)
  action tab.rename --name 'Synthetic split' >/dev/null
  action pane.rename --pane "$left" --name Left >/dev/null
  await test -f "$HOME/left.input"
  if [[ $suite == outline ]]; then
    shot single-type
    key ctrl+space
    await whistle_pane "$left"
    sleep 1.2 # The outline must outlast the transient focus ring.
    whistle_pane "$left"
    shot single-whistle
    key i
    await shared_state '.whistle.mode == "type"'
  fi
  action pane.split --direction right --argv "$(argv right 'Second pane / move here with l')" >/dev/null
  await status ".focused_pane != null and .focused_pane != \"$left\""
  right=$(app status | jq -er .focused_pane)
  action pane.rename --pane "$right" --name Right >/dev/null
  action pane.focus --pane "$left" >/dev/null
  await selected "$left"
  await test -f "$HOME/right.input"
}

# Pin the logical client area before the server maps the window (src/window/placement.rs).
printf '%s\n' '{"state":"windowed","bounds":[0,0,1280,800]}' >"$HERDR_APP_HOME/window.json"
if [[ $suite != first-session ]]; then
  printf '%s\n' '{"frame.welcomed":"skipped"}' >"$HERDR_APP_HOME/shared.json"
fi
printf '%s\n' '{"zoom":1}' >"$HERDR_APP_HOME/settings.json"
keys=$HERDR_APP_HOME/keys.json
case $suite in
  native-browser)
    # WebKit's sandbox maps /var/tmp to /tmp. A runtime directory under
    # /var/tmp would conflict with its private D-Bus proxy mount.
    browser_runtime=$(mktemp -d /tmp/herdr-browser-XXXXXXXXXX)
    export XDG_RUNTIME_DIR=$browser_runtime
    printf '%s\n' '{"zoom":1,"browser_external":"firefox"}' >"$HERDR_APP_HOME/settings.json"
    printf '%s\n' '{"frame.welcomed":"skipped","browser":{"browser":"webkit","title":"WebKit","detail":"Herdr profile"}}' >"$HERDR_APP_HOME/shared.json"
    printf '#!%s\nprintf "%%s\\n" "$@" > %q\n' "$BASH" "$root/external" >"$root/bin/firefox"
    chmod +x "$root/bin/firefox" ;;
  spaces) prepare_spaces ;;
  upgrade)
    # An untouched previous keymap should upgrade before the personal
    # binding checks. A retired layout selection must never open its mods.
    cp "$helpers/../../src/keys/shipped/desktop-whistle-keys.json" "$keys"
    printf '%s\n' '{"frame.welcomed":"skipped","layout":"win98"}' >"$HERDR_APP_HOME/shared.json" ;;
  targets)
    # Exercise optional native navigation without relying on removed Linux defaults.
    printf '%s\n' '{"global":{"alt-l":"pane.go:right","ctrl-1":"tab.select:1","alt-1":"space.select:1","alt-2":"space.select:2","alt-9":"space.select:9"}}' >"$keys" ;;
  dialogs)
    # Occupy the default, forcing the layout fallback. An explicit binding must work too.
    printf '%s\n' '{"global":{"ctrl-space":"pane.go:right","ctrl-alt-r":"pane.resize:right","ctrl-alt-t":"tab.rename","alt-l":"pane.go:right"},
      "layout:main":{"ctrl-g":"nix-whistle.mode:whistle"},"terminal":{"ctrl-shift-f":"terminal.search"}}' >"$keys" ;;
  keyboard-only)
    printf '%s\n' '{"terminal":{"ctrl-right":"send:\u001bf"},"mod:nix-whistle":{"y":"nix-whistle.focus:spaces"}}' >"$keys" ;;
esac
if [[ -f $keys ]]; then cp "$keys" "$root/original-keys.json"; fi

# A headless Weston seat can lack keyboard devices. Use a private, authenticated
# Xvfb for XTest and the same process cleanup slot as start_display.
export XAUTHORITY=$root/Xauthority
cookie=$(python3 -c 'import secrets; print(secrets.token_hex(16))')
touch "$XAUTHORITY"
xauth add :0 . "$cookie"
Xvfb -displayfd 3 -screen 0 1440x900x24 -auth "$XAUTHORITY" -nolisten tcp \
  3>"$root/display" >"$root/weston.log" 2>&1 &
weston_pid=$!
for _ in {1..100}; do
  [[ ! -s $root/display ]] || break
  kill -0 "$weston_pid" || fail 'Xvfb exited.'
  sleep .1
done
DISPLAY=":$(<"$root/display")"
export DISPLAY
[[ $DISPLAY =~ ^:[0-9]+$ ]] || fail 'No private X display.'
xauth add "$DISPLAY" . "$cookie"
start_desktop() {
  "$bin" >>"$root/app.log" 2>&1 </dev/null &
  app_pid=$!
  await status '.layout == "main" and .zoom == 1'
  if [[ $suite == first-session ]]; then opened frame-welcome; else closed; fi
  await shared_state '.whistle.mode == "type" and .whistle.inert == null and ."whistle.config".problems == []'
}
stop_desktop() {
  action window.close >/dev/null
  for _ in {1..100}; do
    kill -0 "$app_pid" 2>/dev/null || break
    sleep .1
  done
  if kill -0 "$app_pid" 2>/dev/null; then fail 'Desktop did not close.'; fi
  wait "$app_pid"
  app_pid=''
}
start_core
trap 'failed "$BASH_COMMAND"' ERR
# Browser tests must never resolve an inherited Chrome data directory.
unset CHROME_USER_DATA_DIR CHROME_CONFIG_HOME
if [[ $suite == browser-tab ]]; then prepare_browser_tab; fi
start_desktop
if [[ $suite == upgrade ]]; then prepare_upgrade "$3"; fi
if [[ ! -f $root/original-keys.json ]]; then cp "$keys" "$root/original-keys.json"; fi
jq -e '.. | objects | select(.id? == "main" and .content.tab? == "active").content.pane |
  select(.border.width == 2 and .selection_outline.whistle_anchor == "whistle-anchor") |
  .selection_outline' "$HERDR_APP_HOME/layouts/main.json" >"$root/outline-colors.json"

start_input() {
  coproc INPUT { exec python3 -u "$helpers/input.py" "$weston_pid" "$app_pid"; }
  driver_pid=$INPUT_PID
  input_fd=${INPUT[1]}
  input_ready
}
start_input
case $suite in
  spaces) test_spaces ;;
  space-forms) test_space_forms ;;
  session-setup) test_session_setup ;;
  input-safety) test_input_safety ;;
  utilities) test_utilities ;;
  prs|prs-merge|prs-cli) test_prs ;;
  automations) test_automations ;;
  artifacts) test_artifacts ;;
  browser-launcher) test_browser_launcher ;;
  browser-tab) test_browser_tab ;;
  native-browser) test_native_browser ;;
  popup-fixes) test_popup_fixes ;;
  first-session) test_first_session ;;
  upgrade) test_upgrade "$3" ;;
  close) test_close ;;
  reopen) test_reopen ;;
  *)
    split_fixture
    case $suite in
      outline) test_outline "$left" "$right" ;;
      fullscreen) test_fullscreen "$left" "$right" ;;
      overlay-feedback) test_overlay_feedback "$left" "$keys" ;;
      dialogs) test_dialogs "$left" "$right" ;;
      keyboard-only) test_keyboard "$left" "$right" ;;
      targets) test_targets "$left" "$right" ;;
      *) fail "Unknown suite: $suite" ;;
    esac ;;
esac
closed
cmp "$keys" "$root/original-keys.json"
exec {input_fd}>&-
wait "$driver_pid"
stop_desktop
trap - ERR
[[ ! -e $root/unexpected-helper ]] || fail "Unexpected helper: $(<"$root/unexpected-helper")"
echo "PASS: $suite"
