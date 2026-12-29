# shellcheck shell=bash
# Real keyboard input and pixels on the private Xvfb only. The site, browser
# profile, external launcher and terminal are disposable fixtures.
test_native_browser() {
  local left port url
  python3 -u "$helpers/browser/page.py" >"$root/port" &
  fixture_pid=$!
  trap 'rc=$?; trap - ERR; set +e; stop_child "$fixture_pid"; (exit "$rc"); cleanup' EXIT
  await test -s "$root/port"
  port=$(<"$root/port")
  url="http://127.0.0.1:$port"
  action space.new --name Browser --folder "$HOME" --argv "$(argv left 'Disposable terminal')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  key shift+u b
  if action browser.open >/dev/null 2>&1; then fail 'Control commands must not open the profile.'; fi
  input browser-slots 1 0
  await shared_state '.whistle.field == "panel"'
  key i
  await shared_state '.whistle.utilityInput == "browser"'
  input native-ready
  input native-text "$url/"
  input native-key Return
  # The WebKit process is already open. Change its toolbar and native
  # entry keys without closing the browser or raising a new window.
  cat >"$HERDR_APP_HOME/keybindings.toml" <<'TOML'
[browser]
address = ["f6"]
search = ["f7"]
[widgets.input]
submit = ["f9"]
[desktop]
whistle = ["ctrl-g"]
[dialog]
cancel = ["f5"]
TOML
  await shared_state '.whistle.desktop.browser | .address == ["f6"] and .leave == ["ctrl-g"] and .submit == ["f9"]'
  input native-key F6
  input native-text "$url/"
  input native-key F9
  input native-pixel 180 360 bddaff
  # Moving focus while WebKit is processing the modifier event can
  # swallow the first character after leaving Find.
  input native-key F7
  input native-pixel 180 360 dbd8ee
  input native-text test
  input native-key F5
  input native-pixel 180 75 ffffff
  input native-click 120 90
  # Escape can restore focus before the click has positioned the caret.
  input native-pixel 180 360 bfdee9
  # The page still receives its own Enter for form submission.
  input native-text syntheticzebralemon
  input native-key Return
  await test -f submitted
  input native-pixel 180 360 bddac0
  shot native-capture
  # The GPUI snapshot must not include the native page or the address bar.
  magick "$evidence/native-capture.png" -crop 1x1+1100+360 +repage -depth 8 rgb:- |
    python3 -c 'import sys; p = sys.stdin.buffer.read(); assert len(p) == 3 and max(p) < 70'
  # Focus must return even if the pointer is still over the child.
  input native-move 200 300
  input native-key ctrl+g
  await shared_state '.whistle.field == "browser" and .whistle.mode == "whistle"'
  unlink "$HERDR_APP_HOME/keybindings.toml"
  await shared_state '.whistle.desktop.browser | .address == ["ctrl-l"] and .cancel == ["escape"]'
  key Escape
  await shared_state '.whistle.field == "panel"'
  test ! -s "$HOME/left.input"
  exec {input_fd}>&-
  wait "$driver_pid"
  stop_desktop
  if grep -aFrl 'syntheticzebralemon' "$HERDR_APP_HOME" "$XDG_DATA_HOME" "$HOME/left.input" "$root/app.log"; then
    fail 'Synthetic field value leaked.'
  fi

  start_desktop
  start_input
  key ctrl+space
  await whistle_pane "$left"
  click 1090 67
  await shared_state '.whistle.utilityInput == "browser"'
  text "$url/next"
  key Return
  input native-ready
  await test -f restored
  input native-pixel 180 360 bddac0
  input native-key ctrl+l
  input native-text "$url/navigation"
  input native-key Return
  input native-pixel 180 360 d9d4f5
  input native-key alt+Left
  input native-pixel 180 360 bddac0
  input native-key alt+Right
  input native-pixel 180 360 d9d4f5
  input native-key alt+Left
  input native-pixel 180 360 bddac0
  # A cancelled address edit cannot redirect the external handoff.
  input native-key ctrl+l
  input native-text "$url/edit"
  input native-key Escape
  input native-click -50 20
  await test -s "$root/external"
  [[ $(<"$root/external") == "$url/next" ]]

  input native-click -20 20
  input native-click -65 65
  input native-pixel 180 360 17191d
  # The page disappears before WebKit finishes the asynchronous removal.
  # Wait for the focused address outline after controls are enabled again.
  input native-pixel 125 6 96b2d7
  input native-key ctrl+l
  input native-text "$url/after"
  input native-key Return
  await test -f cleared
  input native-key ctrl+w
  await shared_state '.whistle.mode == "whistle"'
  test ! -s "$HOME/left.input"
  wait "$fixture_pid"
  trap cleanup EXIT
}
