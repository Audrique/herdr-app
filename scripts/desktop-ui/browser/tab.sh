# shellcheck shell=bash
# Use the normal browser on the private Xvfb, with no debugging connection.
prepare_browser_tab() {
  require google-chrome
  printf '#!%s\necho google-chrome.desktop\n' "$BASH" >"$root/bin/xdg-settings"
  python3 -u "$helpers/browser/page.py" >"$root/port" &
  fixture_pid=$!
  chrome_pid=''
  trap 'rc=$?; trap - ERR; set +e; stop_child "$chrome_pid"; stop_child "$fixture_pid"; (exit "$rc"); cleanup' EXIT
  await test -s "$root/port"
  tab_origin="127.0.0.1:$(<"$root/port")"
  google-chrome --user-data-dir="$XDG_CONFIG_HOME/google-chrome" --profile-directory=Default \
    --no-first-run --no-default-browser-check --disable-background-networking \
    --disable-sync --password-store=basic --host-resolver-rules='MAP * ~NOTFOUND, EXCLUDE 127.0.0.1' \
    "http://$tab_origin/seed" >"$root/chrome.log" 2>&1 &
  chrome_pid=$!
  await test -f ready
}

test_browser_tab() {
  local left chrome
  chrome=$(type -P google-chrome)
  printf '#!%s\nroot=%q\nchrome=%q\n' "$BASH" "$root" "$chrome" >"$root/bin/google-chrome"
  cat >>"$root/bin/google-chrome" <<'SH'
[[ ! -e $root/reject ]] || exit 1
touch "$root/launching"
for _ in {1..100}; do
  if [[ -e $root/proceed ]]; then exec "$chrome" "$@"; fi
  sleep .1
done
exit 1
SH
  chmod +x "$root/bin/google-chrome"
  action space.new --name Browser --folder "$HOME" --argv "$(argv left "http://$tab_origin/navigation")" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  shot address
  key Return l Return j Return
  await shared_state '.browser.links == true'
  key Escape Escape
  await shared_state '.whistle.field == "panel"'
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  text "$tab_origin/tab"
  shot editing
  key Return
  # A tiling window manager can briefly shrink the panel below its
  # minimum during launch. The new page should still receive focus.
  await test -f "$root/launching"
  resize 420 150
  resize 1280 800
  touch "$root/proceed"
  # Only the still-open original tab can acknowledge the storage event.
  await test -f shared-tab
  # Authenticate the focused Chrome window as a child of Herdr. The
  # ordinary Desktop capture intentionally cannot see this surface.
  await shared_state '.whistle.utilityInput == "browser"'
  input native-ready
  # Chrome's own tab strip and keyboard work within a single child.
  input native-key ctrl+t
  input native-text "$tab_origin/navigation"
  input native-key Return
  input native-pixel 5 400 d9d4f5
  input native-key ctrl+w
  input native-ready 1
  input native-pixel 5 400 ffffff
  input native-move 200 300
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  action layout.resize --id panel --px 540 >/dev/null
  # A resize cannot steal focus. A click must pass through on the first try.
  click 1000 345
  input native-ready
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  # A failed second launch must preserve the attached page and allow retry.
  touch "$root/reject"
  input ctrl-click 350 126
  opened toast
  mv "$root/reject" "$root/retried"
  click 1000 345
  input native-ready 1
  input native-pixel 5 400 ffffff
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  closed
  input ctrl-click 350 126
  input native-ready 2
  input native-pixel 5 400 d9d4f5
  input native-key ctrl+w
  input native-ready 1
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  action app.help >/dev/null
  opened help
  key Escape
  closed
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  input native-ready
  input native-text "$tab_origin/form"
  input native-key Return
  await test -f focused
  # Literal edit and navigation keys in a form belong to the page.
  input native-text syntheticzebralemon
  input native-key Return
  await test -f submitted
  input native-key ctrl+w
  await shared_state '.whistle.field == "browser"'
  # Chrome can release focus before its last window closes. Wait for
  # the selected Herdr address field to be back on screen before editing.
  address_shown() {
    app shot "$evidence/after-close.png" >/dev/null &&
      [[ $(magick "$evidence/after-close.png" -format '%[hex:p{960,55}]' info:) == 7FBBFF* ]]
  }
  await address_shown
  [[ ! -s $HOME/left.input && ! -e $HERDR_APP_HOME/data/browser ]]
  kill -0 "$chrome_pid"
  restart_browser_tab "$chrome"
}

restart_browser_tab() {
  # Start cold with a fresh disposable profile. Quit Desktop with the
  # browser still attached. Chrome should release the profile normally.
  mv ready first-ready
  mv restored first-restored
  printf '#!%s\nexec %q --user-data-dir=%q --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1" --disable-background-networking --disable-sync --password-store=basic "$@"\n' \
    "$BASH" "$1" "$XDG_CONFIG_HOME/cold-profile" >"$root/bin/google-chrome"
  chmod +x "$root/bin/google-chrome"
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  text "$tab_origin/seed"
  key Return
  await test -f ready
  input native-ready
  exec {input_fd}>&-
  wait "$driver_pid"
  stop_desktop
  await test ! -L "$XDG_CONFIG_HOME/cold-profile/SingletonLock"
  kill -0 "$chrome_pid"
  start_desktop
  start_input
  click 1090 67
  await shared_state '.whistle.utilityInput == "browser"'
  text "$tab_origin/tab"
  key Return
  await test -f restored
  input native-ready
  input native-key ctrl+w
  await shared_state '.whistle.field == "browser"'
  [[ ! -s $HOME/left.input && ! -e $HERDR_APP_HOME/data/browser ]]
}
