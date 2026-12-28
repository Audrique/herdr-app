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
  local left
  action space.new --name Browser --folder "$HOME" --argv "$(argv left 'Regular tab')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  key Return Return
  await shared_state '.whistle.utilityInput == "browser"'
  text "$tab_origin/tab"
  key Return
  # Only the still-open original tab can acknowledge the storage event.
  await test -f shared-tab
  [[ ! -s $HOME/left.input && ! -e $HERDR_APP_HOME/data/browser ]]
  kill -0 "$chrome_pid"
}
