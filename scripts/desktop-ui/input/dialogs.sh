# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

test_dialogs() {
  local left=$1 right=$2 command
  tab_named() { app ls | jq -e --arg name "$1" 'any(.spaces[].tabs[]; .active and .name == $name)' >/dev/null; }
  unchanged() {
    selected "$left"
    cmp "$HOME/left.grid" "$TMPDIR/left.before"
    cmp "$HOME/right.grid" "$TMPDIR/right.before"
    [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  }
  sleep .3
  cp "$HOME/left.grid" "$TMPDIR/left.before"
  cp "$HOME/right.grid" "$TMPDIR/right.before"

  # Start in TYPE. The fallback and explicit bindings belong to the prompt,
  # even across the stock delayed focus retry. Only plain i re-enters the input.
  key ctrl+alt+t
  opened prompt
  key ctrl+shift+space
  sleep .7
  key k l r shift+i h j j
  action app.help >/dev/null
  await status '.overlays == ["prompt", "help"]'
  key Escape
  opened prompt
  key h h
  sleep .1
  shot rename-cancel
  key Return
  closed
  tab_named 'Synthetic split'
  shared_state '.whistle.mode == "type"'
  unchanged
  key ctrl+g
  await whistle_pane "$left"
  key shift+t r
  opened prompt
  key ctrl+g ctrl+g l shift+i r i ctrl+a
  text hjklir
  # Tab cycles locally. Shift+Tab from Name selects Save; h selects Cancel.
  key ctrl+g shift+Tab h Tab Tab l r alt+l ctrl+alt+r j j h h l l
  shot rename-save
  key Return
  closed
  await tab_named hjklir
  await whistle_pane "$left"
  unchanged

  # Horizontal confirmation row: i/r and vertical motion have no effect.
  key x
  opened confirm
  key ctrl+shift+space h h i r j k ctrl+alt+r Return
  closed
  unchanged
  key r
  await shared_state '.whistle.resize == "pane"'
  action app.help >/dev/null
  opened help
  key ctrl+g r l l l j k ctrl+alt+r i
  text hjklir
  key Escape
  closed
  shared_state '.whistle.resize == "pane"'
  unchanged
  key ctrl+shift+space
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == null'

  # Moving into the page changes the drawn selection without affecting
  # either terminal. Wait for paint as well as overlay creation.
  settings_selection() {
    shot "settings-$1"
    python3 "$helpers/pixels/dialogs.py" "$evidence/settings-$1.png" "$root/outline-colors.json" "$1"
  }
  action app.settings --section alerts >/dev/null
  opened frame-settings
  await settings_selection sidebar
  key l
  await settings_selection content
  key h
  await settings_selection sidebar
  key Escape
  closed
  unchanged

  # The picker, settings and terminal search must never drive the split.
  for command in mod.open:picker app.settings app.history mod.open:machine-add mod.open:new-menu; do
    if [[ $command == mod.open:* ]]; then
      action mod.open --name "${command#*:}" >/dev/null
      opened "${command#*:}"
    else
      action "$command" >/dev/null
      opened "frame-${command#app.}"
    fi
    key ctrl+g r j k l h
    shot "${command##*:}"
    key Escape
    closed
    unchanged
  done
  # Override text-mode traversal and modal actions on a running desktop.
  # The same letters remain literal in the input, including a held shortcut.
  local bindings="$HERDR_APP_HOME/keybindings.json"
  # Install the documented Linux reference with the same mtime as the
  # replacement. Home Manager links often point to files dated at the epoch.
  cp "$helpers/../../docs/keybindings.json" "$TMPDIR/stock-keys.json"
  touch -d @1 "$TMPDIR/stock-keys.json"
  ln -s "$TMPDIR/stock-keys.json" "$bindings"
  await shared_state '.whistle.desktop.dialog.previous == ["shift-tab"]'
  key shift+t r
  opened prompt
  key Escape
  closed
  unchanged
  cat >"$TMPDIR/client-keys.json" <<'JSON'
{
  "widgets": {"input":{"submit":["f9"],"select-all":["f10"]}},
  "dialog": {
    "edit": ["q"], "down": ["d"], "right": ["w"], "pick": ["f8"],
    "previous": ["f7"], "next": ["f6"], "cancel": ["f5"], "filter": ["."]
  }
}
JSON
  touch -d @1 "$TMPDIR/client-keys.json"
  ln -s "$TMPDIR/client-keys.json" "$bindings.next"
  mv -Tf "$bindings.next" "$bindings"
  await shared_state '.whistle.desktop.dialog.previous == ["f7"]'
  key shift+t r
  opened prompt
  text "draft"
  key F10
  text "custom submit"
  key F9
  closed
  await tab_named 'custom submit'
  key shift+t r
  opened prompt
  key ctrl+g q F10
  text "dqwww"
  key F6 w
  shot client-dialog
  key F8
  closed
  await tab_named dqwww
  key shift+t r
  opened prompt
  key F10
  text "discard"
  key F7 h F8
  closed
  tab_named dqwww
  key question
  opened help
  key period
  text "activate"
  shot client-filter
  key F5
  closed
  unchanged
  # The native terminal Find bar uses widget shortcuts for editing and
  # dialog shortcuts while its row of controls owns Whistle.
  key ctrl+shift+f
  sleep .3
  text 'left'
  key F9
  shot client-find-input
  key ctrl+g w h q F10 BackSpace
  key ctrl+g w w w
  shot client-find-close
  key F8 l
  await whistle_pane "$right"
  key h
  await whistle_pane "$left"
  key ctrl+shift+f
  sleep .3
  key F5 l
  await whistle_pane "$right"
  key h
  await whistle_pane "$left"
  unchanged
  ln -s "$TMPDIR/stock-keys.json" "$bindings.next"
  mv -Tf "$bindings.next" "$bindings"
  await shared_state '.whistle.desktop.dialog.previous == ["shift-tab"]'
  cmp "$helpers/../../docs/keybindings.json" "$TMPDIR/stock-keys.json"
  key ctrl+shift+f
  sleep .3
  key ctrl+g l 0 '$' i r
  sleep .1
  shot find-close
  key Return
  key l
  await whistle_pane "$right"
  key h
  await whistle_pane "$left"
  unchanged

  # One row and two footer buttons. A canceled session must not launch anything.
  key s n
  opened nix-space-session
  sleep .3
  key ctrl+g k l r shift+i j j h h i r
  sleep .1
  shot session-cancel
  key Return
  closed
  app ls | jq -e '.spaces | length == 1' >/dev/null
  shared_state '.whistle.field == "spaces"'
  unchanged
  key n
  opened nix-space-session
  sleep .3
  key ctrl+g shift+g g g i ctrl+a
  text 'hjklirggG0$'
  key ctrl+shift+space shift+g 0 '$' Return
  closed
  await status ".space != null and .focused_pane != \"$left\""
  app ls | jq -e 'any(.spaces[]; .active and .name == "hjklirggG0$")' >/dev/null
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
}
