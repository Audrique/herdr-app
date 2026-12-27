# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

test_outline() {
  local left=$1 right=$2
  sleep 1
  cp "$HOME/left.grid" "$TMPDIR/left.before"
  cp "$HOME/right.grid" "$TMPDIR/right.before"
  shot 01-type-left
  key ctrl+space
  await whistle_pane "$left"
  sleep 1.2
  whistle_pane "$left"
  shot 02-whistle-left
  key l
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  shot 03-whistle-right
  # Wait for the pane frames themselves; the published range can lead paint.
  # shellcheck disable=SC2329
  pane_visual() {
    shot "$1"
    magick "$evidence/$1.png" -crop 1010x1+268+400 -depth 8 -format '%c' histogram:info: |
      awk -v marked="$2" '/#C6A0F6/ { cursor += $1 } /#9079B2/ { other += $1 }
        END { exit !(cursor == 4 && other+0 == marked) }'
  }
  key shift+v space h
  await pane_visual pane-skipped 0
  key l space h
  await pane_visual pane-visual 4
  key Escape
  await whistle_pane "$right"
  key r
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == "pane"'
  shot pane-resize
  key ctrl+space
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == null'
  shot pane-normal-restored
  # A second motion after the handoff still navigates the selected field.
  key h
  await whistle_pane "$left"
  key l
  await whistle_pane "$right"
  key i
  await shared_state '.whistle.mode == "type"'
  shot type-right

  # The modal gets the keyboard, not the selection or mode.
  action app.help >/dev/null
  opened help
  selected "$right"
  text 'pane'
  shot 04-dialog-type
  key Escape
  closed
  key ctrl+space
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  action app.help >/dev/null
  opened help
  whistle_pane "$right"
  text 'pane'
  shot 05-dialog-from-whistle
  key Escape
  closed

  cmp "$TMPDIR/left.before" "$HOME/left.grid"
  cmp "$TMPDIR/right.before" "$HOME/right.grid"
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  printf 'Stable PTY grids (columns rows): left %s; right %s\n' "$(tail -1 "$HOME/left.grid")" "$(tail -1 "$HOME/right.grid")"

  await whistle_pane "$right"
  key shift+p
  await shared_state '.whistle.sequence.group == "Panes"'
  await status '.overlays | index("nix-whistle-ui") != null'
  key z
  sleep 1.2
  whistle_pane "$right"
  shot zoom-whistle
  key shift+p z
  sleep 1.2
  whistle_pane "$right"
  key s
  await shared_state '.whistle.mode == "whistle" and .whistle.onTerminal == false and .whistle.field == "spaces"'
  # The shared selection can advance a frame ahead of the footer. Check
  # its fill above and below the text, and ink to the right of the badge.
  # shellcheck disable=SC2329
  list_footer() {
    shot "$1"
    python3 - "$evidence/$1.png" "$2" "$3" <<'PY'
import subprocess, sys
path, y, color = sys.argv[1:]
fill = bytes.fromhex(color.lstrip("#"))
strip = subprocess.check_output(["magick", path, "-crop", f"260x18+4+{y}", "-depth", "8", "rgb:-"])
assert len(strip) == 260*18*3
if not (strip.startswith(fill*260) and strip.endswith(fill*260)):
    sys.exit(1)
# The longest badge is VISUAL LINE. The label starts before x=100.
if not any(strip[(row*260+95)*3:(row+1)*260*3] != fill*165 for row in range(4, 14)):
    sys.exit(1)
PY
  }
  local normal resize_color
  normal=$(jq -r .whistle "$root/outline-colors.json")
  resize_color=$(jq -r .resize "$root/outline-colors.json")
  await list_footer spaces-whistle 386 "$normal"
  key v
  await shared_state '.whistle.visual.kind == "session"'
  await list_footer spaces-visual 386 c6a0f6
  key Escape a
  await shared_state '.whistle.field == "agents" and .whistle.visual == null'
  await list_footer agents-whistle 748 "$normal"
  key s r
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == "sidebar"'
  await list_footer spaces-resize 386 "$resize_color"
  key ctrl+space
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == null'
  key i
  await shared_state '.whistle.mode == "type"'

  # The TYPE look still works when this layout no longer shows a Whistle anchor.
  key ctrl+space
  await whistle_pane "$right"
  action layout.hide --id whistle-anchor >/dev/null
  action pane.focus --pane "$right" >/dev/null
  sleep 1.2
  shot anchor-hidden

  # Give this fixture the ordinary focus behavior of an unmanaged anchor.
  # Only the named whistle-anchor in main intercepts keys without taking
  # focus. Renaming its block also leaves behind the saved hidden flag.
  local layout="$HERDR_APP_HOME/layouts/main.json"
  jq 'del((.. | objects | select(.id? == "main" and .content.tab? == "active").content.pane).selection_outline)
    | (.. | objects | select(.id? == "whistle-anchor").id) = "native-focus"' \
    "$layout" > "$TMPDIR/layout.json"
  mv "$TMPDIR/layout.json" "$layout"
  await shared_state '.whistle | .mode == "type" and (.sticky | not) and .inert == null'
  action pane.focus --pane "$right" >/dev/null
  # With the anchor hidden, TYPE and non-sticky were already true before
  # the file changed. Wait for the native graphite edge in the drawn layout.
  # outlines.py then checks the stroke width and all four edges.
  # shellcheck disable=SC2329
  native_type_drawn() {
    shot native-type
    magick "$evidence/native-type.png" -crop 1280x1+0+400 -depth 8 -format '%c' histogram:info: |
      grep -i '#96b2d7' >/dev/null
  }
  await native_type_drawn
  action nix-whistle.switch-mode >/dev/null
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  shot native-whistle
  check_pixels outlines
}
