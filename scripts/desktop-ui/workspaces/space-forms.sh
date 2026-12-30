# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh. A fresh, empty Desktop; no Worktrunk calls.

# Verify the title, both horizontal edges of the focused control, and the mode
# strip in the same frame. A selected index alone doesn't mean it's on screen.
form_shot() {
  await painted_form "$@" || { cat "$root/form-error" >&2; return 1; }
}
painted_form() {
  shot "$1"
  python3 - "$evidence/$1.png" "$root/outline-colors.json" "$2" "$3" 2>"$root/form-error" <<'PY'
import json, subprocess, sys

path, colors, mode, control = sys.argv[1:]
with open(colors) as file:
    ink = bytes.fromhex(json.load(file)[mode].removeprefix("#"))
w, h = map(int, subprocess.check_output(["magick", "identify", "-format", "%w %h", path]).split())
rgb = subprocess.check_output(["magick", path, "-depth", "8", "rgb:-"])
left, top = (w - 560) // 2, max(8, (h - 540) // 2)

def row(y, x=0, width=560):
    start = (w * y + left + x) * 3
    return rgb[start:start + width * 3]

assert any(max(row(y, 18, 110)) > 220
           for y in range(top+12, top+38)), (path, "title clipped")
assert all(row(y).count(ink) > 480 for y in (h-top-21, h-top-4)), (path, "missing mode strip", mode)
# Field/choice, checkout radio or primary footer button.
x, span = {"field": (125, 380), "left": (125, 160), "right": (345, 160), "save": (505, 20)}[control]
edges = [y for y in range(top+40, h-top-24) if row(y, x, span) == ink * span]
assert len(edges) == 4 and 30 <= edges[-1] - edges[0] <= 40, (path, control, edges)
if control == "save":
    # A full-width menu choice can span the button's x range as well.
    assert edges[0] >= h-top-78 and row(edges[0], 125, 380) != ink * 380, (path, edges)
if control in ("left", "right"):
    # The *other* radio must still be filled (lighter selected background).
    y = (edges[0] + edges[-1]) // 2
    assert (sum(row(y, 297, 5)) > sum(row(y, 516, 5))) == (control == "right"), path
PY
}

test_space_forms() {
  local file=$HERDR_APP_HOME/spaces.json
  action app.welcome >/dev/null
  opened frame-welcome
  resize 780 390
  shot welcome-short
  click 665 330 # Next, above the mode bar.
  sleep .2
  shot welcome-next
  # Page indicator advances from the first dot to the second.
  [[ $(magick "$evidence/welcome-short.png" -format '%[pixel:p{87,331}]' info:) != \
     "$(magick "$evidence/welcome-next.png" -format '%[pixel:p{87,331}]' info:)" ]]
  key Escape
  closed

  # The form must read the live file, including edits made with Desktop open.
  mkdir -p "$HOME"/space{1..20}
  jq -n '[range(1;20) | {name:("Workspace " + tostring),folder:("~/space" + tostring)}]' >"$file"
  # Keep open + typing in one input batch, with no sleep or status check between.
  key --delay 45 ctrl+space shift+s n a b c d e f g
  opened nix-space-create
  form_shot create-name type field
  key Return
  # shellcheck disable=SC2088 # The user types a literal home-relative folder.
  text '~/space20'
  key ctrl+space shift+g
  form_shot create-footer whistle save
  click 618 329
  closed
  jq -e 'length == 20 and .[19] == {name:"abcdefg",folder:"~/space20"}' "$file" >/dev/null
  await shared_state '."nix-whistle.space-groups" | map(select(.path)) | length == 20'

  key --delay 45 s g g e ctrl+a a l p h a
  opened nix-space-edit
  form_shot edit-name type field
  key ctrl+space j j j l 0
  form_shot checkout-zero whistle left
  key '$' '^'
  form_shot checkout-caret whistle left
  key h '$'
  form_shot checkout-end whistle right
  key shift+g Return
  closed
  jq -e '.[0] == {name:"alpha",folder:"~/space1"}' "$file" >/dev/null

  # Open with Agent exposes extra fields. Shrinking around the active editor
  # has to reveal Model, not the top of the form, without losing the buttons.
  resize 800 520
  key s g g e ctrl+space j j j j Return j Return j j i
  form_shot model-medium type field
  resize 780 390
  form_shot model-short type field
  key ctrl+space shift+g
  form_shot edit-footer whistle save
  key Escape
  closed

  resize 1280 800
  key s g g shift+s e ctrl+space k Return shift+g
  opened nix-space-edit
  form_shot edit-last whistle field
  resize 780 390
  form_shot edit-last-short whistle field
  key g g
  form_shot edit-first whistle field
  key j j j j j j j j
  form_shot edit-ninth whistle field
  key shift+g k Return j i ctrl+a r e n a m e d ctrl+space shift+g Return
  closed
  jq -e '.[18].name == "renamed" and .[18].folder == "~/space19"' "$file" >/dev/null

  resize 800 520
  key s g g shift+s x
  opened nix-space-remove
  # Every option is a single row. G moves to the final space and
  # 0 must leave it there. The checkout radios above share a row.
  key Return shift+g
  form_shot remove-last whistle field
  key g g
  form_shot remove-first whistle field
  key shift+g 0 Return shift+g
  form_shot remove-footer whistle save
  key Return
  closed
  jq -e 'length == 19 and .[0].name == "alpha" and .[-1].name == "renamed"' "$file" >/dev/null

  key --delay 45 s g g n a b c d e f g Return
  closed
  await shared_state '."nix-whistle.space-groups"[0].sessions | length == 1'
  app ls | jq -e 'any(.spaces[]; .active and .name == "alpha-1abcdefg")' >/dev/null
  key --delay 45 s g g n ctrl+a h i j k l m n Return
  closed
  await shared_state '."nix-whistle.space-groups"[0].sessions | length == 2'
  app ls | jq -e 'any(.spaces[]; .active and .name == "hijklmn")' >/dev/null
}
