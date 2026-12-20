# shellcheck shell=bash
# Optional Linux integration test. Serve only synthetic content on an ephemeral port.
test_browser() {
  require google-chrome node bun
  local left port
  python3 -u - >"$root/port" <<'PY' &
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header('Content-Type','text/html')
        self.end_headers()
        if self.path == '/?name=hjklx': Path('submitted').touch()
        self.wfile.write(b'''<body style="background:#bddaff"><form><input name=name style="width:90%;height:80px"></form>Local preview</body>''')
    def log_message(self, *args): pass
httpd = HTTPServer(('127.0.0.1', 0), Fixture)
print(httpd.server_port)
httpd.timeout = .5
while not Path('submitted').exists(): httpd.handle_request()
PY
  fixture_pid=$!
  trap 'rc=$?; trap - ERR; set +e; stop_child "$fixture_pid"; (exit "$rc"); cleanup' EXIT
  await test -s "$root/port"
  port=$(<"$root/port")
  action space.new --name Preview --folder "$HOME" --argv "$(argv left 'Browser input')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  shot browser-frame
  key i r
  await shared_state '.whistle.field == "panel" and .whistle.mode == "whistle" and .whistle.resize == null'
  key h
  await whistle_pane "$left"
  key l Return
  await shared_state '.whistle.field == "browser"'
  normal() { shared_state '.whistle | .field == "browser" and .mode == "whistle"'; }
  typing() { shared_state '.whistle | .field == null and .mode == "type" and .utilityInput == "browser"'; }
  await normal
  key l
  shot browser-go
  key h Return
  await typing
  text github.com
  shot browser-web-address
  key Escape
  await normal
  click 1050 67
  await typing
  key ctrl+space
  await normal
  key i
  await typing
  key ctrl+a
  text "127.0.0.1:$port"
  shot browser-address
  no_preview() {
    local files=("$HERDR_APP_HOME"/.nix-browser-* "$HERDR_APP_HOME"/mods/nix-browser-frames-*)
    [[ ! -e ${files[0]} && ! -e ${files[1]} ]]
  }
  no_preview
  key Return
  # A published frame still has to be decoded and drawn by the app. Keep
  # the screenshot that actually shows the synthetic page in the panel.
  browser_pixel() {
    shot "$1"
    magick "$evidence/$1.png" -crop "1x1${3:-+1000+360}" +repage -depth 8 rgb:- | python3 -c '
import sys
pixel = sys.stdin.buffer.read()
expected = bytes.fromhex(sys.argv[1])
sys.exit(not (len(pixel) == 3 and all(abs(x-y) < 6 for x,y in zip(pixel, expected))))' "$2"
  }
  painted() { jq -e '.frame > 0 and (.url | startswith("http://127.0.0.1:"))' "$HERDR_APP_HOME"/.nix-browser-*/state >/dev/null 2>&1; }
  await painted
  await typing
  await browser_pixel browser-page bddaff
  key ctrl+space
  await normal
  key k j Return
  await typing
  key Escape
  await normal
  click 1000 135
  await typing
  text hjklx
  key Return
  await test -f submitted
  key ctrl+space
  await normal
  key Escape
  await shared_state '.whistle.field == "panel"'
  key k
  await shared_state '.whistle.field == "utilities"'
  key j Return
  await normal
  key x
  await no_preview
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]
  wait "$fixture_pid"
  trap cleanup EXIT

  # Turn on Chrome in Settings, then use ordinary Go. Check tmpfs asset and
  # input plumbing against a synthetic peer, never a personal Chrome profile.
  magick -size 320x480 xc:'#55bb77' live.jpg
  bun "$helpers/chrome.ts" &
  fixture_pid=$!
  trap 'rc=$?; trap - ERR; set +e; stop_child "$fixture_pid"; (exit "$rc"); cleanup' EXIT
  await test -s DevToolsActivePort
  mkdir -p "$XDG_CONFIG_HOME/google-chrome"
  mv DevToolsActivePort "$XDG_CONFIG_HOME/google-chrome/"
  action app.settings --section privacy >/dev/null
  opened frame-settings
  # Opening settings can precede both the settings read and first paint.
  await browser_pixel browser-privacy ffffff +1030+185
  click 1038 185
  await jq -e '.browser_use_chrome == true and .telemetry == false' "$HERDR_APP_HOME/settings.json" >/dev/null
  key Escape
  closed
  # Opening the panel through the tab strip transfers focus asynchronously,
  # just as it does for the local preview above.
  key shift+u b
  await shared_state '.whistle.field == "panel"'
  key Return
  await normal
  key i
  await typing
  key ctrl+a
  text site.test
  no_preview
  key Return
  live_painted() { jq -e '.frame > 0 and .url == "https://site.test/inbox"' "$HERDR_APP_HOME"/.nix-browser-*/state >/dev/null 2>&1; }
  await live_painted
  await typing
  await browser_pixel browser-live 55bb77
  key j
  await test -f tab-input
  key ctrl+space
  await normal
  # Chrome briefly rejects a history read while swapping renderers. Back
  # should still navigate once, without restarting the preview.
  key k h h h Return
  await test -f went-back
  key x
  await test -f tab-closed
  await no_preview
  await whistle_pane "$left"
  [[ ! -e unexpected-command && ! -s $HOME/left.input ]]
  action app.settings --section privacy >/dev/null
  opened frame-settings
  await browser_pixel browser-privacy-on 96b2d7 +1030+185
  click 1038 185
  await jq -e 'has("browser_use_chrome") == false and .telemetry == false' "$HERDR_APP_HOME/settings.json" >/dev/null
  key Escape
  closed
  wait "$fixture_pid"
  trap cleanup EXIT
}
