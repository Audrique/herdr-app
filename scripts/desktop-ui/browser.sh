# shellcheck shell=bash
# Optional Linux integration test. Serve only synthetic content on an ephemeral port.
test_browser() {
  require google-chrome node
  local left port
  python3 -u - >"$root/port" <<'PY' &
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header('Content-Type','text/html')
        self.end_headers()
        if self.path == '/?name=hjkl': Path('submitted').touch()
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
  key h
  await whistle_pane "$left"
  key l Return
  await shared_state '.whistle.field == "browser"'
  sleep .3
  key ctrl+space
  await shared_state '.whistle.field == "panel"'
  key Return
  await shared_state '.whistle.field == "browser"'
  sleep .3
  text "127.0.0.1:$port"
  shot browser-address
  no_preview() {
    local files=("$HERDR_APP_HOME"/.nix-browser-* "$HERDR_APP_HOME"/mods/nix-browser-frames-*)
    [[ ! -e ${files[0]} && ! -e ${files[1]} ]]
  }
  no_preview
  key Return
  painted() { jq -e '.frame > 0 and (.url | startswith("http://127.0.0.1:"))' "$HERDR_APP_HOME"/.nix-browser-*/state >/dev/null 2>&1; }
  await painted
  sleep .5
  shot browser-page
  # Confirm the captured image was decoded and painted, not just written to disk.
  magick "$evidence/browser-page.png" -crop 1x1+1000+360 +repage -depth 8 rgb:- | python3 -c '
import sys
pixel = sys.stdin.buffer.read()
assert len(pixel) == 3 and all(abs(x-y) < 6 for x,y in zip(pixel, bytes.fromhex("bddaff"))), pixel'
  click 1000 135
  text hjkl
  key Return
  await test -f submitted
  key ctrl+space
  await shared_state '.whistle.field == "panel"'
  key k
  await shared_state '.whistle.field == "utilities"'
  key Return
  await no_preview
  key p
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]
  wait "$fixture_pid"
  trap cleanup EXIT
}
