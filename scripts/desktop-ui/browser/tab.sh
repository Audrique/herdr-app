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
  # Start in terminal TYPE to exercise mouse activation and the explicit
  # native handoff back to Whistle. Other spaces use the keyboard shortcut.
  click 885 28
  # Explicit activation itself must launch the configured profile.
  # A tiling window manager can briefly shrink the panel below its
  # minimum during launch. The new page should still receive focus.
  await test -f "$root/launching"
  resize 420 150
  resize 1280 800
  # Delay the first map as a tiling window manager can do. Chrome sets
  # the identifying window name before its window is ready for withdrawal.
  input defer-browser
  touch "$root/proceed"
  input map-browser "$chrome_pid"
  # Authenticate the focused Chrome window as a child of Herdr. The
  # ordinary Desktop capture intentionally cannot see this surface.
  await shared_state '.whistle.utilityInput == "browser"'
  input native-ready
  # With another browser already tiled beside Herdr, the same temporary
  # collapse can arrive just after the new child first receives focus.
  input native-resize 420 150
  input browser-slots 0 1
  resize 1280 800
  input native-ready
  # Type into the browser's own address bar without a prior Herdr edit.
  input native-text "$tab_origin/tab"
  input native-key Return
  # Only the still-open original tab can acknowledge the storage event.
  await test -f shared-tab
  await utility_frame browser-typing type 368 722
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
  # An explicit release must survive a collapse as well.
  resize 420 150
  input browser-slots 0 1
  resize 1280 800
  input browser-slots 1 0
  key r
  await shared_state '.whistle.resize == "panel"'
  key h h h h h h h
  await utility_frame browser-wide resize 536 722
  key ctrl+space
  await shared_state '.whistle.field == "browser" and .whistle.resize == null'
  await utility_frame browser-back whistle 536 722
  # The pointer is still over Chrome. Both the frame and the selection
  # restored by Ctrl+Space must move without an extra Escape.
  key h
  await whistle_pane "$left"
  key l i
  input native-ready
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  key k
  await shared_state '.whistle.field == "utilities" and ."nix-whistle.selected-utility" == "browser"'
  key j
  await shared_state '.whistle.field == "panel"'
  [[ ! -s $HOME/left.input ]]
  # Fullscreen removes the footer as well as the surrounding workspace.
  # Exercise real address focus even though the terminal has left the tree.
  key f
  await shared_state '.whistle.fullscreen.id == "browser"'
  input browser-fullscreen
  key e
  await shared_state '.whistle.utilityInput == "browser" and .whistle.fullscreen.id == "browser"'
  input native-ready
  input native-key Escape
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser" and .whistle.fullscreen.id == "browser"'
  key f
  await utility_frame browser-restored whistle 536 722
  # X11 children can otherwise float above the fullscreen terminal.
  key p
  await whistle_pane "$left"
  key f
  await shared_state '.whistle.fullscreen.kind == "pane"'
  input browser-slots 0 1
  key Escape
  await shared_state '.whistle.fullscreen == null'
  input browser-slots 1 0
  key l Return
  await shared_state '.whistle.field == "browser"'
  await utility_frame browser-uncovered whistle 536 722
  # Fullscreen is an explicit handoff, even if a resize has already
  # clipped the focused child. It must not reclaim keys on restoration.
  key e
  input native-ready
  input native-key Escape
  input native-resize 420 150
  input browser-slots 0 1
  await shared_state '.whistle.field == "browser"'
  key p f
  await shared_state '.whistle.fullscreen.kind == "pane"'
  resize 1280 800
  await fullscreen_terminal clipped-pane
  key Escape
  input browser-slots 1 0
  key l Return
  await utility_frame browser-unclipped whistle 536 722
  # A resize cannot steal focus. A click must pass through on the first try.
  click 1000 345
  input native-ready
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  # Changing routing with the browser open must leave its tabs alive.
  click 1185 751
  opened nix-browser
  key Return
  shot browser-choices
  click 467 260 # Browser & profile back arrow
  opened nix-browser
  key j Return
  await shared_state '.browser.links == true'
  shot browser-link-settings
  key Escape
  closed
  input browser-slots 1 0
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
  # A routed link from a fullscreen terminal must reveal the tab, even
  # when Browser is already attached and the terminal is taking input.
  key p
  await whistle_pane "$left"
  key f i
  await shared_state '.whistle.fullscreen.kind == "pane" and .whistle.mode == "type"'
  input browser-slots 0 1
  await fullscreen_terminal link-pane
  input ctrl-click 92 49
  await shared_state '.whistle.fullscreen == null and .whistle.utilityInput == "browser"'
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
  input native-text syntheticzebra
  switch_browser_tabs
  # A still-edited form, even its unsubmitted value, must survive the trip.
  input native-key End
  input native-text lemon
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

open_other_browser() {
  # The tab strip restores the new space's panel after the space changes.
  await whistle_pane "$(app status | jq -er .focused_pane)"
  input browser-slots 0 1
  if [[ -n ${1:-} ]]; then input defer-browser; fi
  key shift+u b
  if [[ -n ${1:-} ]]; then input map-browser "$1"; fi
  input browser-idle
  await shared_state '.whistle.mode == "whistle" and .whistle.field == "panel"'
  key r h
  await shared_state '.whistle.resize == "panel"'
  key l ctrl+space i
  await shared_state '.whistle.utilityInput == "browser"'
  input native-ready
  input native-text "$tab_origin/navigation"
  input native-key Return
  input native-pixel 5 400 d9d4f5
  input browser-slots 1 1
}

switch_browser_tabs() {
  local first second
  first=$(app status | jq -er .space)
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  key shift+u t
  await shared_state '.whistle.field == "panel" and ."nix-whistle.selected-utility" == "tasks"'
  input browser-slots 0 1
  await utility_outline tasks-frame 700 730
  key shift+u b
  await shared_state '.whistle.field == "panel" and ."nix-whistle.selected-utility" == "browser"'
  input browser-slots 1 0

  second=$(action space.new --name Other --folder "$HOME" --argv "$(argv other 'Other terminal')" | jq -er .space)
  await test -f "$HOME/other.input"
  open_other_browser "$chrome_pid"
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  action space.select --id "$first" >/dev/null
  await status ".space == \"$first\""
  click 1000 175
  input native-ready
  input native-pixel 5 400 bfdee9
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  action space.select --id "$second" >/dev/null
  await status ".space == \"$second\""
  click 1000 345
  input native-ready
  input native-pixel 5 400 d9d4f5
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  key x
  input browser-slots 0 1
  action space.select --id "$first" >/dev/null
  input browser-slots 1 0
  click 1000 175
  input native-ready
  input native-pixel 5 400 bfdee9
  [[ ! -s $HOME/other.input ]]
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
  # Both the hidden and visible windows must close on quit. If either
  # survives, Chrome keeps the cold profile locked.
  input native-key ctrl+space
  await shared_state '.whistle.field == "browser"'
  action space.next >/dev/null
  open_other_browser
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
