# shellcheck shell=bash
# No desktop settings or real browser access. Use an existing synthetic Chrome
# profile with a space in its directory and log complete argument vectors.
test_browser_launcher() {
  local left url='https://example.test/a?x=1&b=2' log=$root/browser.log
  mkdir -p "$XDG_CONFIG_HOME/google-chrome/"{Default,"Profile 2"}
  printf '%s\n' '{"profile":{"last_used":"Profile 2","info_cache":{"Default":{"name":"Personal"},"Profile 2":{"name":"Work"}}}}' >"$XDG_CONFIG_HOME/google-chrome/Local State"
  printf '#!%s\necho google-chrome.desktop\n' "$BASH" >"$root/bin/xdg-settings"
  printf '#!%s\njq -cn --args \x27$ARGS.positional\x27 -- "$@" >>%q\n' "$BASH" "$log" >"$root/bin/google-chrome"
  printf '#!%s\nprintf "%%s\\n" "$@" >>%q\n' "$BASH" "$root/system.log" >"$root/bin/xdg-open"
  chmod +x "$root/bin/"{xdg-settings,google-chrome,xdg-open}
  action space.new --name Browser --folder "$HOME" --argv "$(argv left "$url")" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  shot browser-terminal
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  key Return
  await shared_state '.whistle.field == "browser"'
  shot browser-launcher
  key l l
  shot browser-open
  [[ ! -e $log ]]
  key Return
  await test -s "$log"
  jq -e '. == ["--profile-directory=Profile 2","--no-first-run","--no-default-browser-check","--restore-last-session"]' "$log" >/dev/null
  key h Return
  await shared_state '.whistle.utilityInput == "browser"'
  text example.com
  key Return
  await shared_state '.whistle.field == "browser"'
  await jq -se 'length == 2 and .[1] == (.[0] + ["https://example.com"])' "$log" >/dev/null
  key i
  await shared_state '.whistle.utilityInput == "browser"'
  key ctrl+a BackSpace Escape
  await shared_state '.whistle.field == "browser"'
  key l
  [[ ! -e $HERDR_APP_HOME/data/browser ]]
  # An existing browser_external setting takes precedence over XDG until
  # the user pins another browser and profile in this panel.
  printf '#!%s\nprintf "%%s\n" "$#" >%q\n' "$BASH" "$root/firefox.log" >"$root/bin/firefox"
  chmod +x "$root/bin/firefox"
  jq '.browser_external = "firefox"' "$HERDR_APP_HOME/settings.json" >"$root/configured.json"
  mv "$root/configured.json" "$HERDR_APP_HOME/settings.json"
  key Return
  await test -s "$root/firefox.log"
  [[ $(<"$root/firefox.log") == 0 ]]
  key j Return
  sleep .3
  shot browser-choices
  key j j j Return
  await shared_state '.browser.profile == "Default" and .browser.links == false'
  click 1030 67
  await shared_state '.whistle.utilityInput == "browser"'
  text localhost:3000/hjklx
  key Return
  await shared_state '.whistle.field == "browser"'
  browser_called() {
    jq -se --arg url "$2" "length == $1 and .[-1] == [\"--profile-directory=Default\", \"--no-first-run\", \"--no-default-browser-check\", \"--restore-last-session\", \$url]" "$log" >/dev/null
  }
  await browser_called 3 http://localhost:3000/hjklx
  click 1030 173
  await shared_state '.browser.links == true'
  shot browser-links-on
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]

  # The link preference and profile apply after restart without opening the utility.
  exec {input_fd}>&-
  wait "$driver_pid"
  stop_desktop
  # Opening Browser installed editor declarations next to nested imports.
  # Simulate upgrading from a bundle that didn't ship the launcher yet.
  local mod=$HERDR_APP_HOME/mods/nix-browser record=$HERDR_APP_HOME/installed-addons.json
  test -s "$mod/shared/input/gpui-kit.d.ts"
  mv "$mod/launcher.js" "$root/launcher.js"
  jq 'del(.["nix-browser"]["launcher.js"])' "$record" >"$root/old.json"
  mv "$root/old.json" "$record"
  # A custom link handler on the fixture layout exercises the other
  # terminal path. The first click is consumed and the second passes through.
  mkdir "$HERDR_APP_HOME/mods/test-links"
  printf '%s\n' '{"place":"none","link_handlers":[{"kind":"url","pattern":"^https://example"}]}' >"$HERDR_APP_HOME/mods/test-links/mod.json"
  cat >"$HERDR_APP_HOME/mods/test-links/link.js" <<'JS'
import { shared, setShared } from "herdr";
export function handleLink() {
  const result = shared("test.link") ? "pass" : "handled";
  setShared("test.link", result);
  return result;
}
JS
  start_desktop
  cmp "$mod/launcher.js" "$root/launcher.js"
  start_input
  await shared_state '.browser.links == true and .browser.profile == "Default"'
  shot browser-restarted
  input ctrl-click 350 126
  await browser_called 4 "$url"
  # A visible font change tells us when Desktop applied the new handlers.
  local layout="$HERDR_APP_HOME/layouts/main.json"
  cp "$layout" "$root/initial-layout.json"
  jq '.link_handlers = ["test-links"] | .font_size = 15' "$layout" >"$root/links.json"
  mv "$root/links.json" "$layout"
  await status '.font_size == 15'
  shot browser-custom
  input ctrl-click 350 126
  await shared_state '."test.link" == "handled"'
  browser_called 4 "$url"
  input ctrl-click 350 126
  await shared_state '."test.link" == "pass"'
  await browser_called 5 "$url"
  mv "$root/initial-layout.json" "$layout"
  await status '.font_size == 14'
  await shared_state '.whistle.mode == "type" and .whistle.inert == null'
  [[ ! -e $root/system.log ]]
  key ctrl+space shift+u b
  await shared_state '.whistle.field == "panel"'
  key Return j j Return
  await shared_state '.browser.links == false'
  key x
  await whistle_pane "$left"
  input ctrl-click 350 126
  await test -s "$root/system.log"
  [[ $(<"$root/system.log") == "$url" && ! -s $HOME/left.input ]]
  browser_called 5 "$url"
}
