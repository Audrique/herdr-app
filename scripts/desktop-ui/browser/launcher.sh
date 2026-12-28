# shellcheck shell=bash
# Exercise explicit activation without desktop settings or real browser access.
stub_browser_panel() {
  printf '#!%s\necho google-chrome.desktop\n' "$BASH" >"$root/bin/xdg-settings"
  # Replace only the helper. Unexpected attempts to start a browser
  # directly still fail the test, as does passing a URL over argv.
  printf '#!%s\n' "$BASH" >"$root/bin/herdr-webkit-python"
  cat >>"$root/bin/herdr-webkit-python" <<'SH'
set -eu
read -r config
while IFS= read -r line; do
  case $line in
    new) printf '%s\n' "$config" >"$XDG_CONFIG_HOME/../new-tab.json"
      exit 0 ;;
    "open "*) jq -cn --argjson launch "$config" --arg url "${line#open }" \
      '$launch + {url:$url}' >>"$XDG_CONFIG_HOME/../browser.log"
      exit 0 ;;
  esac
done
SH
  chmod +x "$root/bin/"{xdg-settings,herdr-webkit-python}
}

# Use an existing synthetic Chrome profile with a space in its directory.
test_browser_launcher() {
  local left url='https://example.test/a?x=1&b=2' log=$root/browser.log
  mkdir -p "$XDG_CONFIG_HOME/google-chrome/"{Default,"Profile 2"}
  printf '%s\n' '{"profile":{"last_used":"Profile 2","info_cache":{"Default":{"name":"Personal"},"Profile 2":{"name":"Work"}}}}' >"$XDG_CONFIG_HOME/google-chrome/Local State"
  stub_browser_panel
  printf '#!%s\nprintf "%%s\\n" "$@" >>%q\n' "$BASH" "$root/system.log" >"$root/bin/xdg-open"
  chmod +x "$root/bin/xdg-open"
  action space.new --name Browser --folder "$HOME" --argv "$(argv left "$url")" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  shot browser-terminal
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  await test -s "$root/new-tab.json"
  jq -e '(.program | endswith("/google-chrome")) and .chromium and
    .args == ["--profile-directory=Profile 2","--no-first-run","--no-default-browser-check","--ozone-platform=x11","--new-window"]' "$root/new-tab.json" >/dev/null
  shot browser-address
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  key Return
  await shared_state '.whistle.utilityInput == "browser"'
  [[ ! -e $log ]]
  text example.com
  key Return
  await test -s "$log"
  jq -e '(.program | endswith("/google-chrome")) and .chromium and
    .args == ["--profile-directory=Profile 2","--no-first-run","--no-default-browser-check","--ozone-platform=x11","--new-window"] and .url == "https://example.com/"' "$log" >/dev/null
  await shared_state '.whistle.field == "browser"'
  [[ ! -e $HERDR_APP_HOME/data/browser ]]
  # The existing browser_external setting takes precedence over XDG until
  # a browser and profile are pinned.
  jq '.browser_external = "firefox"' "$HERDR_APP_HOME/settings.json" >"$root/configured.json"
  mv "$root/configured.json" "$HERDR_APP_HOME/settings.json"
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  text example.org
  key Return
  await jq -se 'length == 2 and (.[1].program | endswith("/firefox")) and .[1].args == ["--new-window"] and .[1].url == "https://example.org/"' "$log" >/dev/null
  await shared_state '.whistle.field == "browser"'
  key l Return
  shot browser-settings
  key Return
  sleep .3
  shot browser-choices
  key j j j Return
  await shared_state '.browser.profile == "Default" and .browser.links == false'
  key j Return
  await shared_state '.browser.links == true'
  shot browser-links-on
  key e
  await shared_state '.whistle.utilityInput == "browser"'
  text localhost:3000/hjklx
  key Return
  browser_called() {
    jq -se --arg url "$2" --argjson count "$1" 'length == $count and
      .[-1].args == ["--profile-directory=Default","--no-first-run","--no-default-browser-check","--ozone-platform=x11","--new-window"] and
      .[-1].url == $url' "$log" >/dev/null
  }
  await browser_called 3 http://localhost:3000/hjklx
  await shared_state '.whistle.field == "browser"'
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]

  # The link preference and profile apply after restart when a link reveals the utility.
  exec {input_fd}>&-
  wait "$driver_pid"
  stop_desktop
  # Opening Browser installed editor declarations next to nested imports.
  # Simulate upgrading from a bundle that didn't ship preferences yet.
  local mod=$HERDR_APP_HOME/mods/nix-browser record=$HERDR_APP_HOME/installed-addons.json
  test -s "$mod/shared/input/gpui-kit.d.ts"
  mv "$mod/preferences.js" "$root/preferences.js"
  jq 'del(.["nix-browser"]["preferences.js"])' "$record" >"$root/old.json"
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
  cmp "$mod/preferences.js" "$root/preferences.js"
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
  click 1250 68
  shot browser-link-settings
  click 1030 178
  await shared_state '.browser.links == false'
  action layout.hide --id panel >/dev/null
  input ctrl-click 350 126
  await test -s "$root/system.log"
  [[ $(<"$root/system.log") == "$url" && ! -s $HOME/left.input ]]
  browser_called 5 "$url"
}
