# shellcheck shell=bash
# Sourced only by the private Xvfb driver. No network or real agent.
test_prs() {
  local left terminal folder=$HOME/project
  app check "$HERDR_APP_HOME/mods/prs"
  app check "$HERDR_APP_HOME/mods/help" 2>&1 | tee "$root/help-check.log"
  if grep -Eq 'WARN .*reload' "$root/help-check.log"; then
    fail 'Checking Help should retire its focus timer without reporting a reload.'
  fi
  git init -q -b review "$folder"
  git -C "$folder" remote add origin https://github.com/example/project.git
  if [[ $suite == prs-merge || $suite == prs-cli ]]; then
    printf '#!%s\n' "$python" >"$root/bin/gh"
    cat "$helpers/utilities/prs-merge-gh.py" >>"$root/bin/gh"
    echo 1 >"$HOME/stack-size"
    echo preview >"$HOME/case"
  else
    printf '#!%s\n' "$BASH" >"$root/bin/gh"
    cp "$helpers/../../tests/frontend/pull-requests/fixtures/description.md" "$HOME/description.md"
    cat "$helpers/utilities/prs-gh.sh" >>"$root/bin/gh"
  fi
  # Both panes report the same idle agent. Focus the left pane and verify
  # that only the rightmost one receives a confirmed review.
  local idle=$'\033]7501;state=idle:app=fixture\007'
  action space.new --name Search --folder "$folder" --argv "$(argv left "${idle}Search parser · local review")" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  terminal=$(app ls | jq -er --arg p "$left" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  action pane.split --direction right --argv "$(argv right "${idle}Review agent")" >/dev/null
  await test -f "$HOME/right.input"
  action pane.focus --pane "$left" >/dev/null
  key ctrl+space
  await whistle_pane "$left"
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  typing() { await shared_state '.whistle | .mode == "type" and .utilityInput == "prs" and (.onTerminal | not)'; }
  # The shell can publish focus before the next GPUI paint. Wait for the
  # expected outline in the actual frame, including on software Vulkan.
  # Name, vertical search range, minimum edge length, optional panel
  # bounds and minimum/maximum distance between the top and bottom edges.
  outlined() {
    shot "$1"
    python3 - "$evidence/$1.png" "$root/outline-colors.json" "${@:2}" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
top, bottom, length, *bounds = map(int, sys.argv[3:])
left, width, height, *maximum = bounds or (905, 1280, 0)
edges = [y for y in range(top, bottom) if color * length in rgb[(width*y+left)*3:width*(y+1)*3]]
if not edges or not height <= edges[-1] - edges[0] <= (maximum[0] if maximum else bottom - top):
    sys.exit(1)
Path(sys.argv[1]).with_suffix(".y").write_text(str((edges[0] + edges[-1]) // 2))
PY
  }
  if [[ $suite == prs-cli ]]; then
    test_prs_cli
    return
  fi
  # A toolbar click and a keyboard activation both land on the frame.
  # The visible frame loads the repository without activating a row.
  click 818 27 # PRs, first of five utilities at the fixture's 1280px width
  field panel
  await test -f "$HOME/lists"
  if [[ $suite == prs-merge ]]; then
    test_prs_merge
    return
  fi
  # Resize belongs to the frame. The review keeps its own r below.
  key r h h
  await utility_frame prs-wide resize 416 722
  key l l ctrl+space
  await utility_frame prs-restored whistle 368 722
  key Return
  field prs
  # The fake CLI can write its marker before Desktop has received the
  # response. Only complete lists should be reused on the next visit.
  await outlined first-list-loaded 95 160 200
  key Escape
  field panel
  key x
  await whistle_pane "$left"
  key u
  field utilities
  await shared_state '."nix-whistle.selected-utility" == "prs"'
  key Return
  field panel
  key x
  await whistle_pane "$left"
  key shift+u p
  field panel
  await outlined prs-frame 755 770 200
  # The frame owns fullscreen. After entering the list, Escape restores
  # the panel and f keeps its file browsing meaning inside the review.
  key f
  await shared_state '.whistle.fullscreen.id == "prs"'
  key Return
  field prs
  await shared_state '.whistle.fullscreen.id == "prs"'
  key Escape
  await shared_state '.whistle.fullscreen == null and .whistle.field == "prs"'
  # Require both edges at the restored panel position. An old fullscreen
  # frame can show the same selected row with only one edge in this band.
  await outlined repository-heading 95 160 200 905 1280 24
  # Three entrances to this panel, including the toolbar and Shift+U p,
  # share the same fresh list after rediscovering the local checkout.
  [[ $(wc -l <"$HOME/lists") -eq 1 ]]
  key Return j
  await outlined folded-link 135 205 200
  key k Return
  key g g
  await outlined prs-ready 130 360 200 905 1280 37
  # The outline must stay on the same PR for every horizontal motion.
  for stroke in l h 0 dollar; do
    key "$stroke"
    await outlined "same-pr-$stroke" 130 360 200 905 1280 37
    [[ $(<"$evidence/same-pr-$stroke.y") == "$(<"$evidence/prs-ready.y")" ]]
  done
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  stored() { grep -qsF "$1" "$HERDR_APP_HOME"/data/prs/store-*.json; }
  sleep .5
  shot repository
  if stored Branch; then return 1; fi
  # The link form owns TYPE. Back via the toolbar must not fetch details.
  key shift+g j Return
  typing
  text hjklx
  key Escape
  field prs
  key shift+Tab
  await outlined link-back 46 80 20
  click 933 62
  await outlined repository-return 188 355 200
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  core label "$terminal" herdr.pr.42=https://github.com/example/project/pull/42 >/dev/null
  await stored Reported
  await test -f "$HOME/views"
  key shift+g j Return
  typing
  text 57
  shot link
  key Return
  await stored Pinned
  field prs
  files_verified() { [[ $(wc -l <"$HOME/views") -ge "$1" ]]; }
  await outlined linked-pr 130 360 200 905 1280 37
  click 1230 62 # Header refresh icon
  await files_verified 2
  sleep .5
  key g g k
  # Capture both edges. A frame between gg and k can show the first
  # card's top edge in the same band as the session heading.
  await outlined expanded 95 160 200 905 1280 24
  # The outline stays on the heading. Wait for the cards underneath it
  # to disappear and return before moving to the first PR.
  session_fold() {
    local changed
    shot "$1"
    changed=$(magick "$evidence/expanded.png" "$evidence/$1.png" -crop 300x110+930+165 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == collapsed ]]; then (( changed > 500 )); else (( changed == 0 )); fi
  }
  key Return
  await session_fold collapsed
  key Return
  await session_fold expanded-again
  # Select across This session and Other open PRs without activating cards.
  key j shift+v shift+g
  await shared_state '.["nix-whistle.pr-view"].pulls == 3'
  key space
  await shared_state '.["nix-whistle.pr-view"].pulls == 2'
  selection_painted() {
    shot "$1"
    magick "$evidence/$1.png" -crop 350x640+910+110 -depth 8 -format '%c' histogram:info: |
      awk '/#494D64/ { fill += $1 } /#C6A0F6/ { cursor += $1 } /#9079B2/ { marked += $1 }
        END { exit !(fill > 10000 && cursor > 100 && marked > 100) }'
  }
  await selection_painted pr-selection
  key Escape
  await shared_state '.["nix-whistle.pr-view"].pulls == null and .whistle.field == "prs"'
  key g g
  await outlined prs 130 360 200 905 1280 37
  key Return
  await files_verified 3
  sleep .5
  await outlined first-post 223 318 200
  key Tab dollar
  await outlined detail 176 259 110 905 1280 29
  key 0
  await outlined overview 176 259 110 905 1280 29
  # Read through a single fenced block taller than the viewport, then
  # select the second comment after the submitted review. Wait for paint
  # before paging a measured Markdown row or sampling its position.
  key shift+Tab
  await outlined opening-post 223 318 200
  key ctrl+d
  await outlined end-of-post 675 765 200
  key j
  await outlined history-loader 665 765 200 905 1280 26
  key j
  await outlined first-comment 565 765 200 905 1280 80
  key j
  await outlined submitted-review 610 765 200 905 1280 60
  key j
  await outlined second-comment 500 765 200 905 1280 118
  # Keep the loader's rendered coordinates, even if a font change moves it.
  key k k k
  await outlined visible-loader 260 500 200 905 1280 24
  key j j j
  await outlined reading 500 765 200 905 1280 118
  same_comment() {
    outlined "$1" 500 765 200 905 1280 118 || return 1
    [[ $(<"$evidence/$1.y") == "$(<"$evidence/reading.y")" ]] || return 1
    # Compare the selected author's comment and code, clear of the scrollbar.
    local top=$(( $(<"$evidence/reading.y") - 58 ))
    local changed
    changed=$(magick "$evidence/reading.png" "$evidence/$1.png" -crop "298x116+930+$top" +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    (( changed == 0 ))
  }
  # Count from the first file visit. Automatic list polling may have
  # verified #42 earlier on slower desktops.
  local verified
  verified=$(( $(wc -l <"$HOME/views") + 1 ))
  key Tab Right Return
  await files_verified "$verified"
  await outlined changes 199 309 200 905 1280 44
  key Escape
  await same_comment reading-return
  click 1000 "$(<"$evidence/visible-loader.y")"
  await test -f "$HOME/older"
  history_drawn() {
    same_comment paged-comment || return 1
    local changed
    changed=$(magick "$evidence/reading.png" "$evidence/paged-comment.png" -crop 285x70+935+318 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    (( changed > 200 ))
  }
  await history_drawn
  cmp <(printf 'page\n') "$HOME/older"
  click 1160 "$(<"$evidence/detail.y")" # Files changed
  await outlined pointer-changes 199 309 200 905 1280 44
  key Tab Left
  await outlined files-tabs 145 228 110 905 1280 25
  click 988 "$(<"$evidence/files-tabs.y")" # Conversation
  await same_comment pointer-overview
  click 1160 "$(<"$evidence/detail.y")"
  await outlined pointer-file-return 199 309 200 905 1280 44
  # The same f shortcut opens Files changed from Conversation, then opens the
  # inline browser for the selected file. Leave it without losing focus.
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "detail"'
  key f
  await outlined quick-changes 199 309 200 905 1280 44
  key f
  await shared_state '."nix-whistle.pr-view".page == "browse"'
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  key Escape
  await outlined quick-return 199 309 200 905 1280 44
  # Revisiting Changes must reuse the verified page, including its SHA
  # check. Count the fake CLI calls made by the native view.
  [[ $(grep -cF 'pulls/42/files?' "$HOME/requests") -eq 1 ]]
  [[ $(wc -l <"$HOME/views") -eq $verified ]]
  # The same selected file survives stacking the panel and restoring it.
  resize 520 640
  await outlined stacked-changes 330 610 200 269 520 48
  resize 1280 800
  await outlined changes-restored 199 309 200 905 1280 44
  click 1000 "$(<"$evidence/changes-restored.y")"
  sleep .3
  await outlined patch 705 749 200
  # The file chooser lives above the patch. Test real punctuation routing,
  # keyboard and pointer selection, then return to the original code line.
  file_changed() {
    local changed
    shot "$1"
    changed=$(magick "$evidence/patch.png" "$evidence/$1.png" -crop 135x24+1000+51 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == first-file || $1 == clicked-file || $1 == alias-back ]]; then (( changed == 0 )); else (( changed > 100 )); fi
  }
  local aliases="$HERDR_APP_HOME/keybindings.toml"
  cat >"$aliases" <<'TOML'
[review]
previous-file = [",", "["]
next-file = [".", "]"]
TOML
  await shared_state '.whistle.navigation | .previous == "," and .next == "."'
  key period
  await file_changed alias-next
  key comma
  await file_changed alias-back
  # Both secondary aliases should still cycle files.
  key bracketright
  await file_changed alias-second
  key bracketleft
  await file_changed alias-back
  unlink "$aliases"
  await shared_state '.whistle.navigation | .previous == "[" and .next == "]"'
  key bracketright
  await file_changed next-file
  await shared_state '."nix-whistle.pr-view".hunks == true and .whistle.navigation.next == "]"'
  key question
  opened help
  shot hunk-guide
  key Escape
  closed
  resize 520 640
  await outlined narrow-diff 350 610 160 269 520 0
  # Both hunks fit on screen. Check that the selected line actually
  # changes with } and returns to the same place with {.
  hunk_cursor() {
    local changed
    shot "$1"
    changed=$(magick "$evidence/narrow-diff.png" "$evidence/$1.png" -crop 200x138+280+405 +repage \
      -compose Difference -composite -colorspace Gray -threshold 4% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == narrow-hunk ]]; then (( changed > 500 )); else (( changed == 0 )); fi
  }
  key braceright
  await hunk_cursor narrow-hunk
  key braceleft
  await hunk_cursor narrow-reset
  key f
  await shared_state '."nix-whistle.pr-view".page == "browse"'
  await outlined narrow-browser 363 606 150 269 520 0
  key question
  opened help
  shot narrow-guide
  key Escape
  closed
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  resize 1280 800
  await outlined restored-diff 705 749 200
  key bracketleft
  await file_changed first-file
  key f shift+g
  await outlined file-picker 176 242 200
  key Return
  await file_changed picked-file
  click 1000 123
  await file_changed clicked-file
  # Filtering stays local. A shortcut letter in the query must be typed,
  # never sent to the terminal or used to close the panel.
  local editor_keys="$HERDR_APP_HOME/keybindings.toml"
  printf '%s\n' '[dialog]' 'cancel = ["f5"]' '[widgets.input]' 'submit = ["f9"]' >"$editor_keys"
  await shared_state '.whistle.desktop | .cancel == "F5" and .submit == "F9"'
  key f i
  typing
  text index
  key Escape
  typing
  shot client-filter-keys
  key F5
  field prs
  await outlined filtered-file 136 210 200
  key Return
  await file_changed opened-match
  key f i
  typing
  text parser.js
  key F9
  field prs
  unlink "$editor_keys"
  await shared_state '.whistle.desktop | .cancel == "Esc" and .submit == "Enter"'
  await file_changed clicked-file
  [[ $(grep -cF 'pulls/42/files?' "$HOME/requests") -eq 1 ]]
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  key shift+Tab
  await outlined patch-back 46 80 20
  key Return
  sleep .2
  key Return
  sleep .2
  field prs
  await outlined patch-return 705 749 200
  # Include context and a removed line. The selected range must be
  # saved on the old side without posting or typing into the terminal.
  key g g j # First code line under the hunk header.
  key shift+v j
  await shared_state '."nix-whistle.pr-view" == {"page":"diff","lines":2,"hunks":false}'
  visual_painted() {
    shot visual-lines
    # The patch border, not just the mode bar below it, turns purple.
    magick "$evidence/visual-lines.png" -crop 350x25+910+715 -depth 8 -format '%c' histogram:info: |
      grep -Ei '^ *[0-9]{3,}:.*#c6a0f6' >/dev/null || return 1
    magick "$evidence/visual-lines.png" -crop 350x550+910+160 -depth 8 -format '%c' histogram:info: |
      grep -Ei '^ *[0-9]{3,}:.*#9079b2' >/dev/null
  }
  await visual_painted
  # Opening the mode-bar guide should leave the selected lines intact.
  click 1220 789
  opened help
  shot pr-diff-guide
  key Escape
  closed
  await shared_state '."nix-whistle.pr-view" == {"page":"diff","lines":2,"hunks":false}'
  key c
  typing
  text "test whitespace only input"
  await stored "test whitespace only input"
  await stored startLine
  await stored LEFT
  shot comment-popup
  key Escape
  field prs
  key r
  await outlined review-local 81 155 200
  key j j Return
  await outlined agent-confirm 81 155 200
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input && ! -f $HOME/reviews ]]
  key j Return
  await grep -q 'test whitespace only input' "$HOME/right.input"
  grep -q 'Address this review comment' "$HOME/right.input"
  stored "test whitespace only input"
  [[ ! -s $HOME/left.input && ! -f $HOME/reviews ]]
  await outlined sent-review 125 205 200
  key j j j Return
  await outlined review-confirm 81 155 200
  [[ ! -f $HOME/reviews ]]
  key j Return
  await test -f "$HOME/reviews"
  range_cleared() { stored Reported && ! stored "test whitespace only input"; }
  await range_cleared
  key BackSpace
  await outlined visual-return 705 749 200
  key k
  key r
  await outlined review-tray 81 155 200
  key BackSpace
  await outlined review-return 705 749 200
  [[ ! -f $HOME/posts ]]
  key Down j j j Return
  sleep .5
  await outlined thread 155 262 200 905 1280 65
  key shift+Tab
  await outlined thread-back 46 80 20
  key Return
  await outlined patch-thread 705 749 200
  action layout.resize --id panel --px 584 >/dev/null
  await outlined wide 705 749 500 685 1280 0
  action layout.resize --id panel --px 368 >/dev/null
  # Compare only the rendered code, clear of the terminal and scrollbars.
  patch_position() {
    local changed
    shot "$1"
    changed=$(magick "$evidence/patch-thread.png" "$evidence/$1.png" -crop 310x230+930+130 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == panned* ]]; then (( changed > 500 )); else (( changed == 0 )); fi
  }
  await patch_position restored
  key l
  await patch_position panned
  key h
  await patch_position unpanned
  key dollar
  await patch_position panned-end
  key 0
  await patch_position unpanned-start
  # Route all eight motions through remapped, native strokes while the
  # same patch is mounted. A key that leaks into the terminal fails below.
  cat >"$aliases" <<'TOML'
[movement]
left = ["b"]
down = ["d"]
up = ["w"]
right = ["z"]
[normal]
first = ["q"]
last = ["L"]
row-start = ["1"]
row-end = ["9"]
TOML
  await shared_state '.whistle.navigation | .move == "d/w" and .pan == "b/z"'
  key z
  await patch_position panned-alias
  key b
  await patch_position unpanned-alias
  key 9
  await patch_position panned-end-alias
  key 1
  await patch_position unpanned-start-alias
  key q q
  await shared_state '."nix-whistle.pr-view".row == "heading"'
  key d
  await shared_state '."nix-whistle.pr-view".row == null'
  key w
  await shared_state '."nix-whistle.pr-view".row == "heading"'
  key shift+l
  await shared_state '."nix-whistle.pr-view".row == null'
  unlink "$aliases"
  await shared_state '.whistle.navigation | .move == "j/k" and .pan == "h/l"'
  # Page up clamps on the hunk. Shift+Tab reaches Back. From the
  # first row, page down clamps to the last line even past the edge.
  key ctrl+u k shift+Tab
  await outlined page-back 46 80 20
  key Tab ctrl+d j j k k k k i
  typing
  text reviewnote
  await stored reviewnote
  key ctrl+space
  field prs
  await outlined popup-done 685 767 20
  click 1010 643 # Native editor in the popup over the diff
  typing
  key End
  action mod.open --name picker >/dev/null
  opened picker
  key Escape
  closed
  typing
  text hjklx
  await stored reviewnotehjklx
  shot draft
  key Escape
  field prs
  await outlined edit-done 685 767 20 905 1280 16
  key shift+Tab
  await outlined edit-back 46 80 20
  key Return
  await outlined patch-draft 705 749 200
  key Escape
  await outlined file-return 199 309 200 905 1280 44
  key shift+Tab
  await outlined changes-back 46 80 20
  key Return
  # Open the agent picker, then leave without starting a program.
  key shift+g ctrl+d ctrl+d k Return
  await outlined agents 81 155 200
  key shift+Tab
  await outlined agents-back 46 80 20
  key Return
  key k Return
  typing
  key Escape
  field prs
  key j Return
  await outlined confirm 81 155 200
  key shift+Tab
  await outlined confirm-back 46 80 20
  [[ ! -f $HOME/posts ]]
  key Return
  await outlined edit-return 255 357 200
  key Return
  await outlined confirm-again 81 155 200
  [[ ! -f $HOME/posts ]]
  key j Return
  await test -f "$HOME/posts"
  sleep .4
  key p
  await whistle_pane "$left"
  # Keep the same checkout visit when moving back into the panel.
  key u j
  field panel
  key Return
  field prs
  key shift+Tab
  await outlined reentered-back 46 80 20
  key Return
  await outlined reentered-list 130 360 200 905 1280 37

  # Two late reports build on #42. The unrelated linked PR stays separate.
  core label "$terminal" herdr.pr.68=https://github.com/example/project/pull/68 >/dev/null
  core label "$terminal" herdr.pr.71=https://github.com/example/project/pull/71 >/dev/null
  three_reports() { [[ $(grep -oF Reported "$HERDR_APP_HOME"/data/prs/store-*.json | wc -l) -eq 3 ]]; }
  await three_reports
  local views requests
  # The last request is logged before the response is rendered. Wait until
  # the Updating label disappears before moving to the stack header.
  # Exclude the refresh icon, which has its own keyboard outline.
  stack_ready() {
    local changed
    shot stack-refreshed
    changed=$(magick "$evidence/prs.png" "$evidence/stack-refreshed.png" -crop 55x25+1150+51 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    (( changed == 0 ))
  }
  refresh_stack() {
    views=$(wc -l <"$HOME/views")
    key shift+r
    await files_verified "$((views+1))"
    await stack_ready
    key g g k
    await outlined "$1" 139 182 200 905 1280 24
  }
  await stack_ready
  refresh_stack stack-list
  requests=$(wc -l <"$HOME/requests")
  key Return
  await outlined preview-stack 108 213 200 905 1280 44
  key ctrl+d
  await outlined stack-footer 280 480 200 905 1280 40
  key ctrl+u
  await outlined stack-top 108 213 200 905 1280 44
  key j h l
  await outlined stack-middle 150 287 200 905 1280 44
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  key Return
  await outlined layer-overview 220 475 200 905 1280 40
  key k
  await outlined stack-offer 220 310 200 905 1280 23
  key Return
  await outlined stack-current 150 287 200 905 1280 44
  resize 520 640
  await outlined narrow-stack 328 612 175 269 520 45
  resize 1280 800
  await outlined stack-restored 150 287 200 905 1280 44
  key shift+Tab
  await outlined stack-back 46 80 20
  key Return
  await outlined stack-offer-return 220 310 200 905 1280 23
  key Escape
  await outlined stack-middle-return 150 287 200 905 1280 44
  key shift+Tab
  await outlined stack-first-back 46 80 20
  key Return
  await outlined stack-list-return 139 182 200 905 1280 24

  # Starting from the session list, create a native stack from the
  # three-layer preview. Inspecting and cancelling must remain local.
  key Return
  await outlined creation-preview 108 213 200 905 1280 44
  await shared_state '."nix-whistle.pr-view".action == "create"'
  requests=$(wc -l <"$HOME/requests")
  click 1200 62
  await outlined creation-confirm 81 155 200
  key Return
  await shared_state '."nix-whistle.pr-view".page == "stack"'
  [[ $(wc -l <"$HOME/requests") == "$requests" && ! -e $HOME/created ]]
  key shift+g j Return
  await outlined create-recheck 81 155 200
  key shift+g Return
  await test -f "$HOME/created"
  members_read() { [[ -s $1 && $(sort -u "$1" | wc -l) == 4 ]]; }
  await members_read "$HOME/create-read-back"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await stack_ready
  cmp <(printf 'create\n') "$HOME/created"
  key g g k
  # The creation receipt occupies one line above the session heading.
  await outlined creation-list 175 214 200 905 1280 24
  merge_popup() {
    shot "$1"
    magick "$evidence/$1.png" -crop 350x320+910+250 -depth 8 -format '%c' histogram:info: |
      awk '/#A6BD91/ { green += $1 } END { exit !(green > 1000) }'
  }
  # The newly created stack has a draft tip. Show the blocker in place.
  key Return
  await shared_state '.["nix-whistle.pr-view"].popup and .["nix-whistle.pr-view"].action == "return"'
  key x
  await shared_state '."nix-whistle.pr-view".page == "list"'

  # Switch to an independent fixture with two existing layers. Previewing
  # all four stays local. Only the two additions go to the fake API.
  touch "$HOME/extend"
  refresh_stack addition-list
  requests=$(wc -l <"$HOME/requests")
  key Return
  await outlined addition-preview 108 213 200 905 1280 44
  await shared_state '."nix-whistle.pr-view".action == "extend"'
  key question
  opened help
  shot stack-guide
  key question
  closed
  click 1200 62 # Add to stack in the sticky header
  await outlined addition-confirm 81 155 200
  key Return
  opened_preview() { shared_state '."nix-whistle.pr-view".page == "stack"'; }
  await opened_preview
  [[ $(wc -l <"$HOME/requests") == "$requests" && ! -f $HOME/appended ]]
  key shift+Tab l Return
  await outlined addition-recheck 81 155 200
  key shift+g Return
  await test -f "$HOME/appended"
  # A list is visible before the first refreshed response. Finish reading
  # all four members before changing the fixture for the next scenario.
  await members_read "$HOME/append-read-back"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await stack_ready
  cmp <(printf 'append\n') "$HOME/appended"
  # A confirmed heading opens methods over the list, with no second map.
  touch "$HOME/stacked"
  refresh_stack confirmed-list
  # A workspace switch can hide this window during a read or a
  # confirmation. Observe the 200 ms visibility timer while unmapped.
  workspace_return() {
    input workspace-away
    sleep .6
    input workspace-back
    field prs
  }
  touch "$HOME/hold-options"
  click 981 "$(<"$evidence/confirmed-list.y")"
  await shared_state '.["nix-whistle.pr-view"].page == "merge" and .["nix-whistle.pr-view"].popup'
  await test -f "$HOME/options-started"
  input workspace-away
  sleep .6
  mv "$HOME/hold-options" "$HOME/resume-options"
  input workspace-back
  field prs
  await merge_popup stack-methods
  await outlined stack-default 260 590 200 905 1280 28
  changed_method() {
    outlined stack-method 260 590 200 905 1280 28 &&
      ! cmp -s "$evidence/stack-default.y" "$evidence/stack-method.y"
  }
  key k
  await changed_method
  requests=$(wc -l <"$HOME/requests")
  workspace_return
  await outlined stack-method-return 260 590 200 905 1280 28
  cmp "$evidence/stack-method.y" "$evidence/stack-method-return.y"
  [[ $(wc -l <"$HOME/requests") -eq $requests ]]
  key x
  await shared_state '.["nix-whistle.pr-view"].page == "list"'
  workspace_return
  await outlined stack-dismissed 139 182 200 905 1280 24
  key m
  await merge_popup stack-keyboard
  key Return
  await shared_state '.["nix-whistle.pr-view"].page == "confirm-action" and .["nix-whistle.pr-view"].row == null'
  workspace_return
  await shared_state '.["nix-whistle.pr-view"].page == "confirm-action" and .["nix-whistle.pr-view"].row == null'
  shot stack-confirm-return
  key k
  await shared_state '.["nix-whistle.pr-view"].row == "toolbar"'
  key Return
  await shared_state '.["nix-whistle.pr-view"].page == "list"'
  workspace_return
  [[ ! -e $HOME/merged ]]
  await outlined confirmed-return 139 182 200 905 1280 24

  # PR cards remain directly accessible. The badge inside Conversation
  # still navigates to the current layer, even without a description.
  key j j
  await outlined native-middle 190 342 200 905 1280 37
  # Browse from the selected list card without creating a link or
  # opening Stack actions. Keyboard and click land on the same layer.
  requests=$(wc -l <"$HOME/requests")
  key shift+Tab Return
  await opened_preview
  await outlined stack-from-card 123 241 200 905 1280 43
  key g g
  await outlined stack-tip 85 143 200 905 1280 43
  key shift+g
  await outlined stack-base 190 350 200 905 1280 43
  key Escape
  await shared_state '.["nix-whistle.pr-view"].page == "list" and .["nix-whistle.pr-view"].row == "toolbar"'
  key Tab
  await outlined card-restored 190 342 200 905 1280 37
  click 1142 62
  await opened_preview
  await outlined stack-from-click 123 241 200 905 1280 43
  [[ $(<"$evidence/stack-from-card.y") == "$(<"$evidence/stack-from-click.y")" ]]
  key Escape
  await outlined click-restored 190 342 200 905 1280 37
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  click 1050 "$(<"$evidence/native-middle.y")"
  await outlined confirmed-layer 220 475 200 905 1280 40
  key Tab k
  await outlined layer-summary 82 206 200 905 1280 78
  click 1012 139
  await opened_preview
  await outlined current-member 123 241 200 905 1280 43
  [[ $(<"$evidence/current-member.y") == "$(<"$evidence/stack-from-card.y")" ]]
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "detail"'
  key shift+Tab shift+g ctrl+d ctrl+d Return
  await stored Hidden
  key g g k
  await outlined partial-list 139 182 200 905 1280 24
  requests=$(wc -l <"$HOME/requests")
  key m
  await shared_state '.["nix-whistle.pr-view"].popup and .["nix-whistle.pr-view"].action == "return"'
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  key x
  await outlined partial-return 139 182 200 905 1280 24

  # Sample the rail below the first card's badge. Removing the middle
  # layer must break the connector between the two remaining cards.
  rail_colors() {
    local y=$(( $(<"$evidence/$1.y") + 43 ))
    magick "$evidence/$1.png" -crop "14x5+921+$y" -format '%k' info:
  }
  [[ $(rail_colors confirmed-return) -gt 1 ]]
  [[ $(rail_colors partial-return) -eq 1 ]]
  key j
  await outlined partial-top 150 280 200 905 1280 37
  key j
  await outlined partial-bottom 185 330 200 905 1280 37
  # Review the bottom PR. Confirming once must issue one SHA-pinned
  # squash to the fake GitHub CLI.
  key Return
  await outlined merge-overview 223 318 200
  await shared_state '."nix-whistle.pr-view".action == "merge"'
  key question
  opened help
  shot overview-guide
  key Escape
  closed
  key m
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  await outlined merge-methods 194 415 200 905 1280 50
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "detail"'
  # Merge is in the box below the discussion. Its pointer target and
  # the selected GitHub method must stay reachable under the terminal.
  # Pass the Checks heading and its three entries, then the stack
  # heading and both loaded layers. The trunk label is inert.
  key shift+g j j j j j j j j
  await outlined wide-merge 400 768 200 905 1280 45
  resize 520 640
  await outlined narrow-merge 421 613 150 269 520 45
  click 380 "$(<"$evidence/narrow-merge.y")"
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  await outlined narrow-methods 394 613 150 269 520 50
  resize 1280 800
  await outlined merge-header 194 415 200 905 1280 50
  key Return
  await outlined merge-confirm 80 155 200
  # The title and body are local until the explicit final confirmation.
  # Enter in the title edits the body. Escape returns to the same field.
  key j
  await shared_state '."nix-whistle.pr-view".row == "commit"'
  key i
  typing
  text hjklx
  key Return
  typing
  text "local changes"
  key Escape
  field prs
  await shared_state '."nix-whistle.pr-view".row == "commit"'
  [[ ! -f $HOME/merged ]]
  key g g
  await outlined merge-cancel 80 155 200
  key Return
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  [[ ! -f $HOME/merged ]]
  key Return
  await outlined merge-recheck 81 155 200
  key shift+g Return
  await test -f "$HOME/merged"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await test -f "$HOME/merge-read-back"
  await stack_ready
  cmp <(printf 'merge\n') "$HOME/merged"
  cmp <(printf 'policy\npolicy\npolicy\npolicy\npolicy\n') "$HOME/policy"
  cmp <(printf 'queue\nqueue\nqueue\nqueue\nqueue\n') "$HOME/queue"
  shot merged

  # Browse and filter a 103-file PR. Preview the next batch without
  # committing the selection, then reopen it from cache and choose a file.
  key shift+g Return
  await outlined large-overview 205 475 200 905 1280 40
  # Page through wrapped activity below the pinned title and tabs. A
  # jump to the last row skips checks and reviews we haven't measured.
  key ctrl+d
  await outlined large-activity 192 493 200 905 1280 55
  key shift+g ctrl+d
  await outlined large-footer 705 770 200 905 1280 27
  key ctrl+u
  await outlined large-review 192 493 200 905 1280 55
  key shift+Tab
  await outlined large-back 46 80 20
  key shift+Tab
  await outlined large-tabs 142 252 110 905 1280 25
  key shift+Tab
  # The draft has no merge action and ignores m.
  key m
  await shared_state '."nix-whistle.pr-view" == {"page":"detail","lines":0}'
  key f
  await outlined large-changes 187 312 200 905 1280 42
  # The title and tabs stay pinned while a full page of files scrolls.
  # Click file 100, move to file 101 in the next batch, and return.
  key ctrl+d
  await outlined file-page 650 765 200 905 1280 40
  key shift+g j
  await outlined more-files 679 765 200 905 1280 25
  key k
  await outlined last-file 609 746 200 905 1280 40
  click 1050 "$(<"$evidence/last-file.y")"
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  await outlined batch-end 690 750 200
  batch_title() {
    local changed
    shared_state '."nix-whistle.pr-view".page == "diff"' || return 1
    shot "$1"
    changed=$(magick "$evidence/batch-end.png" "$evidence/$1.png" -crop 135x24+1000+51 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == batch-return ]]; then (( changed == 0 )); else (( changed > 100 )); fi
  }
  key bracketright
  await grep -qF 'pulls/99/files?per_page=100&page=2' "$HOME/requests"
  await batch_title next-batch
  key bracketleft
  await batch_title batch-return
  key Escape
  await outlined last-file-return 630 765 200 905 1280 40
  key Tab h
  await outlined pinned-tabs 142 252 110 905 1280 25
  key shift+Tab g g
  await outlined first-file-return 187 312 200 905 1280 42
  key f
  await shared_state '."nix-whistle.pr-view".page == "browse"'
  await outlined large-browser 150 220 200
  await shared_state '."nix-whistle.pr-view".action == "batches"'
  # Widen while browsing. The files and code should now scroll side by
  # side. Page through the large batch, then return to the same patch.
  action layout.resize --id panel --px 736 >/dev/null
  await outlined side-browser 185 247 215 525 1280 16
  key ctrl+d
  await outlined side-page 320 740 215 525 1280 16
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  await outlined side-diff 96 752 390 800 1280 550
  # The gutter stays put when code scrolls horizontally. Use the first
  # selection as the color reference so this follows the bundled theme.
  patch_cursor() {
    shot "$1"
    python3 - "$evidence/side-diff.png" "$evidence/$1.png" "$2" "$3" <<'PY'
import subprocess, sys
from pathlib import Path
def gutter(path):
    return subprocess.check_output(["magick", str(path), "-crop", "64x800+810+0", "+repage", "-depth", "8", "rgb:-"])
stride = 64 * 3
first = gutter(sys.argv[1])
selected = first[153*stride:153*stride+3]
assert selected != first[213*stride:213*stride+3]
path = Path(sys.argv[2])
now = gutter(path)
start, end = map(int, sys.argv[3:])
if selected * 16 not in b"".join(now[y*stride:y*stride+3] for y in range(start, end)):
    sys.exit(1)
# The same line numbers and highlight must return at the bottom of the
# patch. The next hunk has a similar highlight but different line numbers.
band = slice(125*stride, 725*stride)
if path.stem == "long-back":
    sys.exit(now[band] != gutter(path.with_name("long-mark.png"))[band])
if path.stem == "long-next":
    sys.exit(now[band] == gutter(path.with_name("long-previous.png"))[band])
PY
  }
  key bracketright
  await shared_state '."nix-whistle.pr-view".hunks == true'
  await patch_cursor long-start 128 181
  key ctrl+d
  await patch_cursor long-page 660 735
  key ctrl+u
  await patch_cursor long-up 117 166
  key shift+g
  await patch_cursor long-end 683 735
  key k k k k k
  await patch_cursor long-mark 548 627
  key bracketleft
  await shared_state '."nix-whistle.pr-view".hunks == false'
  await patch_cursor long-leave 128 181
  key bracketright
  await shared_state '."nix-whistle.pr-view".hunks == true'
  await patch_cursor long-back 548 627
  key braceleft
  await patch_cursor long-previous 128 181
  key braceright
  await patch_cursor long-next 128 181
  key bracketleft
  await shared_state '."nix-whistle.pr-view".hunks == false'
  await patch_cursor long-reset 128 181
  key f
  await outlined side-reopen 185 247 215 525 1280 16
  action layout.resize --id panel --px 368 >/dev/null
  await outlined inline-reopen 150 220 200
  resize 520 640
  await outlined narrow-batches 370 608 160 269 520 0
  resize 1280 800
  await outlined browser-restored 150 220 200
  key question
  opened help
  shot file-guide
  key Escape
  closed
  key i
  typing
  text ranking
  key Escape
  field prs
  key l
  await outlined large-match 150 220 200
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  shot large-cancel
  key f l
  await outlined large-cached 150 220 200
  key j Return
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  shot large-opened
  # Resolve personal shortcuts again while this exact diff is open. An
  # unbound ] cannot switch files and an unbound f cannot open the picker.
  printf '%s\n' '{"keys":{"down":["z"]},"map":{"]":null,"f":null,"v":null}}' >"$HERDR_APP_HOME/whistle.json"
  await shared_state '.whistle.navigation | .move == "z/k" and .files == "" and .next == "" and .visual == "V"'
  key bracketright f
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  shot personal-diff
  key question
  opened help
  shot personal-guide
  key Escape
  closed
  # The client overlay is read live. Exercise the real key events, guide
  # and selection, while the independent personal layer remains in place.
  local bindings="$HERDR_APP_HOME/keybindings.json"
  printf '%s\n' '{"actions":{"guide":["Q"],"visual":["w"]},"review":{"browse-files":["b"],"next-file":["."]}}' >"$bindings"
  await shared_state '.whistle.shortcutLabel == "Q" and (.whistle.navigation | .files == "b" and .next == "." and .visual == "w" and .move == "z/k")'
  key question shift+q
  opened help
  shot client-guide
  key shift+q
  closed
  key b
  await shared_state '."nix-whistle.pr-view".page == "browse"'
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  printf '%s\n' '{"actions":{"close":["c"]}}' >"$bindings"
  await shared_state '."whistle.config".problems | any(.source == "keybindings.json")'
  await shared_state '.whistle.shortcutLabel == "Q"'
  printf '%s\n' '{}' >"$bindings"
  await shared_state '.whistle.shortcutLabel == "?" and .whistle.navigation.files == ""'
  printf '%s\n' '{}' >"$HERDR_APP_HOME/whistle.json"
  await shared_state '.whistle.navigation | .move == "j/k" and .files == "f" and .next == "]" and .visual == "v"'
  key ctrl+d j l l
  # Wait until both the cursor and horizontal thumb have moved. The
  # outline itself is identical during the preceding frames.
  batch_moved() {
    shot batch-two-patch
    [[ $(magick "$evidence/batch-two-patch.png" -format \
      '%[fx:p{914,713}.b>p{914,693}.b && p{935,729}.b<p{980,729}.b]' info:) == 1 ]]
  }
  await batch_moved
  key Escape
  # File 102 (ranking.test.ts) is the middle row of the last batch.
  await outlined large-return 300 358 200 905 1280 42
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=1' "$HOME/requests") -eq 1 ]]
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=2' "$HOME/requests") -eq 1 ]]
  # R refreshes Conversation and the diff data. The same head and base
  # still own file 102, its cursor, viewport and horizontal pan.
  local details
  details=$(wc -l <"$HOME/large-reads")
  key Escape
  await shared_state '.["nix-whistle.pr-view"].page == "detail"'
  # Send f before the replacement Conversation can paint or return
  # its first network read. The new page must honor the tab request.
  key --delay 0 shift+r f
  refreshed_detail() { [[ $(wc -l <"$HOME/large-reads") -gt $details ]]; }
  await refreshed_detail
  await shared_state '.["nix-whistle.pr-view"].page == "files" and .["nix-whistle.pr-view"].action != "loading"'
  await outlined batch-two-refresh 300 358 200 905 1280 42
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=1' "$HOME/requests") -eq 1 ]]
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=2' "$HOME/requests") -eq 2 ]]
  key Return
  await shared_state '.["nix-whistle.pr-view"].page == "diff"'
  patch_restored() {
    shot batch-two-restored
    [[ $(magick "$evidence/batch-two-patch.png" "$evidence/batch-two-restored.png" -crop 310x524+931+197 +repage \
      -compose Difference -composite -colorspace Gray -threshold 8% -format '%[fx:round(mean*w*h)]' info:) -lt 20 ]]
  }
  await patch_restored
  key Escape
  await shared_state '.["nix-whistle.pr-view"].page == "files"'
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]
  cmp <(printf 'post\n') "$HOME/posts"
  cleared() { stored Reported && ! stored reviewnote; }
  await cleared
  # Cold load on a different session. The checkout already has 98
  # GitHub layers plus two proposals. Opening the preview costs one query.
  local rollout sibling
  touch "$HOME/long-stack"
  requests=$(wc -l <"$HOME/requests")
  action space.new --name Rollout --folder "$folder" --argv "$(argv rollout 'Search rollout')" >/dev/null
  await test -f "$HOME/rollout.input"
  rollout=$(app status | jq -er .focused_pane)
  action pane.split --direction right --argv "$(argv sibling 'Second terminal')" >/dev/null
  await test -f "$HOME/sibling.input"
  sibling=$(app status | jq -er .focused_pane)
  action pane.focus --pane "$rollout" >/dev/null
  await whistle_pane "$rollout"
  key shift+u p
  field panel
  key Return
  field prs
  await stored Checkout
  await stack_ready
  # Long lists use a separate virtual renderer. Check the fill and cursor there too.
  key g g v shift+g
  await shared_state '.["nix-whistle.pr-view"].pulls == 100'
  await selection_painted rollout-selection
  key Escape
  key g g k
  # The virtual list may keep its heading in view or scroll it offscreen.
  # Distinguish the preview heading from the taller first PR painted
  # between gg and k. They can start at exactly the same pixel.
  await outlined rollout-list 110 190 200 905 1280 30 34
  key Return
  await shared_state '."nix-whistle.pr-view".action == "extend"'
  await outlined rollout-preview 82 226 200 905 1280 65
  # The panel may still publish its cursor if a render runs out of time.
  # Check the selection in the actual frame at both ends of a full page.
  key ctrl+d
  await outlined rollout-page 525 765 200 905 1280 65
  # Leave a scrolled, virtualized stack open while moving by keyboard
  # and mouse. The exact layer must be outlined again with no refetch.
  key p
  await whistle_pane "$rollout"
  key l
  await whistle_pane "$sibling"
  key h
  await whistle_pane "$rollout"
  click 712 327
  await whistle_pane "$sibling"
  click 368 327
  await whistle_pane "$rollout"
  key l
  await whistle_pane "$sibling"
  key l
  field panel
  key Return
  field prs
  await outlined rollout-refocused 525 765 200 905 1280 65
  cmp "$evidence/rollout-page.y" "$evidence/rollout-refocused.y"
  # Compare card content too. Exclude the transient scrollbar on the right.
  [[ $(magick "$evidence/rollout-page.png" "$evidence/rollout-refocused.png" -crop 335x681+915+86 +repage \
    -compose Difference -composite -colorspace Gray -format '%[fx:round(mean*w*h)]' info:) -eq 0 ]]
  [[ $(wc -l <"$HOME/requests") -eq $((requests+1)) ]]
  [[ ! -s $HOME/sibling.input ]]
  key shift+g j
  await outlined rollout-add 675 765 200 905 1280 40
  key Return
  await outlined rollout-confirm 81 155 200
  key Escape
  await outlined rollout-return 675 765 200 905 1280 40
  key ctrl+u
  await outlined rollout-up 82 345 200 905 1280 65
  # Check Back and the first actual layer independently.
  key shift+Tab
  await outlined rollout-back-key 46 80 20
  key Tab g g
  await outlined rollout-first 82 226 200 905 1280 65
  key Escape
  await outlined rollout-back 110 190 200 905 1280 30 34
  cmp "$evidence/rollout-list.y" "$evidence/rollout-back.y"
  click 1050 "$(<"$evidence/rollout-back.y")"
  await opened_preview
  await outlined rollout-click 82 226 200 905 1280 65
  [[ $(wc -l <"$HOME/requests") -eq $((requests+1)) ]]
  [[ ! -s $HOME/rollout.input ]]
  # Two independent changes to the same base. The fake server advances it
  # only after the first write, and a second Enter cannot resubmit a batch.
  key x
  await whistle_pane "$sibling"
  touch "$HOME/batch"
  action space.new --name Batch --folder "$folder" --argv "$(argv batchpr 'Selected PRs')" >/dev/null
  await test -f "$HOME/batchpr.input"
  key shift+u p
  field panel
  key Return
  field prs
  await outlined batch-ready 95 160 200
  # The first PR has a pending optional check. Both the single and
  # selection menus should still paint a green merge action in the popup.
  key j m
  await shared_state '.["nix-whistle.pr-view"].page == "merge"'
  await merge_popup single-merge
  key shift+g Return
  await shared_state '.["nix-whistle.pr-view"].page == "confirm-action" and .["nix-whistle.pr-view"].popup'
  key x
  await shared_state '.["nix-whistle.pr-view"].page == "list" and .whistle.field == "prs"'
  await outlined single-merge-return 130 210 200 905 1280 37
  key v shift+g
  await shared_state '.["nix-whistle.pr-view"].pulls == 2'
  key m
  await shared_state '.["nix-whistle.pr-view"].action == "methods"'
  await merge_popup selected-merge
  key shift+g Return
  await shared_state '.["nix-whistle.pr-view"].action == "confirm"'
  [[ ! -e $HOME/batch-writes ]]
  key shift+g Return Return
  await shared_state '.["nix-whistle.pr-view"].action == "progress"'
  shot batch-progress
  await shared_state '.["nix-whistle.pr-view"].action == "result"'
  cmp <(printf '501\n502\n') "$HOME/batch-writes"
  [[ ! -s $HOME/batchpr.input ]]
  status '.errors == []'
  # Confirm the drawn selection changes from frame to row to patch, and
  # disappears while the native editor owns input.
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
back = subprocess.check_output(["magick", str(Path(sys.argv[1]) / "patch-back.png"), "-depth", "8", "rgb:-"])
assert any(color * 10 in back[(1280*y+905)*3:(1280*y+940)*3] for y in range(46, 80)), "Back isn't outlined"
for name, lo, hi in [("prs-frame", 700, 730), ("prs-ready", 37, 42), ("prs", 37, 42),
                     ("patch", 525, 565), ("draft", 0, 0)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    edges = [y for y in range(46, 770) if color * 200 in rgb[(1280*y+900)*3:1280*(y+1)*3]]
    if name == "draft":
        assert not edges, (name, edges)
    else:
        assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
PY
}
