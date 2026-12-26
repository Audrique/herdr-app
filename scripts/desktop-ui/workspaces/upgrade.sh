# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.
prepare_upgrade() {
  local legacy=$1 home=$HERDR_APP_HOME mods=$HERDR_APP_HOME/mods mod
  local outline=shared/input/field-outline.js
  local stale=00000000000000000000000000000000-field-outline.js
  local record=$home/installed-addons.json
  cmp "$keys" "$helpers/../../defaults/keys.json"
  status '.layout == "main"'
  for mod in ci-dash recap herdr-md whistle whistle-ui files changes win98; do [[ ! -e $mods/$mod ]]; done
  for mod in feedback palette whatsnew; do [[ ! -e $home/frame/$mod ]]; done
  for mod in nix-whistle nix-whistle-ui; do
    test -s "$mods/$mod/LICENSE"
    app check "$mods/$mod"
  done
  app check "$mods/sheet-tabs"
  local terminal
  terminal=$(action space.new --name Upgrade --argv "$(argv left 'Upgrade fixture')" | jq -er .terminal)
  await test -f "$HOME/left.input"
  action layout.select --stack panel-body --child tasks >/dev/null
  action layout.show --id panel >/dev/null
  action layout.resize --id sidebar --px 302 >/dev/null
  stop_desktop

  # Start the sidebar with saved pins for this terminal and one offline machine.
  if [[ -d $home/data/sheet-side ]]; then mv "$home/data/sheet-side" "$root/first-sidebar"; fi
  mkdir -p "$home/data/agents"
  jq -n --arg id "$terminal" '{pins: ([$id, "offline/t1"] | tojson)}' >"$home/data/agents/store.json"
  cp "$home/data/agents/store.json" "$root/original-agents.json"

  # Reproduce an old Nix basename and two retired add-ons. One has personal edits.
  for mod in nix-space-{create,edit,remove,session}; do
    mv "$mods/$mod/$outline" "$mods/$mod/$stale"
  done
  for mod in ci-dash recap; do
    mkdir "$mods/$mod"
    cp "$mods/nix-whistle/LICENSE" "$mods/$mod/"
  done
  printf 'personal\n' >"$mods/ci-dash/local.txt"
  jq --arg outline "$outline" --arg stale "$stale" 'with_entries(if (.key | startswith("nix-space-")) then
    .value |= (.[$stale] = .[$outline] | del(.[$outline])) else . end) |
    .recap = {LICENSE: .["nix-whistle"].LICENSE} | .["ci-dash"] = .recap |
    del(.["nix-whistle"].LICENSE, .["nix-whistle-ui"].LICENSE)' "$record" >"$root/old.json"
  cp "$root/old.json" "$record"
  rm "$mods"/nix-whistle{,-ui}/LICENSE
  printf 'hidden\n' >"$mods/nix-whistle/.local"
  mkdir "$mods/nix-whistle-ui/.empty"
  jq '.terminal["Secondary-Space"] = "app.help" | .global["alt-shift-w"] = "whistle.switch-mode"' \
    "$keys" >"$root/original-keys.json"
  cp "$root/original-keys.json" "$keys"
  printf '%s\n' '{"mods":{"personal":false}}' >"$home/whistle.json"
  cp "$home/settings.json" "$root/settings.json"
  jq '(.children[] | select(.id=="work").children) |= map(select(.id | startswith("whistle-") | not))' \
    "$home/layouts/main.json" >"$root/personal.json"
  cp "$root/personal.json" "$home/layouts/personal.json"
  if [[ -n $legacy ]]; then
    cp -RL "$legacy"/whistle{,-ui} "$mods/"
    chmod -R u+w "$mods"/whistle{,-ui}
  fi
  start_desktop
  pin_restored() {
    core get --json "$terminal" | jq -e '.labels["herdr.pinned"] == "1"' >/dev/null &&
      jq -se 'any(.[]; .["agents.pendingPins"]? == "[\"offline/t1\"]")' "$home/data/sheet-side"/store-*.json >/dev/null
  }
  await pin_restored
  cmp "$root/original-agents.json" "$home/data/agents/store.json"
  for mod in nix-space-{create,edit,remove,session}; do
    [[ -s $mods/$mod/$outline && ! -e $mods/$mod/$stale ]]
    jq -e --arg mod "$mod" --arg outline "$outline" --arg stale "$stale" \
      '.[$mod] | has($outline) and (has($stale) | not)' "$record" >/dev/null
    app check "$mods/$mod"
  done
  [[ ! -e $mods/recap && $(<"$mods/ci-dash/local.txt") == personal ]]
  jq -e 'has("ci-dash") or has("recap") | not' "$record" >/dev/null
  [[ ! -e $mods/nix-whistle/LICENSE && ! -e $mods/nix-whistle-ui/LICENSE ]]
  [[ $(<"$mods/nix-whistle/.local") == hidden && -d $mods/nix-whistle-ui/.empty ]]
  cmp "$home/settings.json" "$root/settings.json"
  cmp "$home/layouts/personal.json" "$root/personal.json"
  jq -e '.nodes.sidebar.size.px == 302 and .nodes.panel.hidden == false and .nodes["panel-body"].active == "tasks"' \
    "$home/layouts/.state/main.json" >/dev/null
}

test_upgrade() {
  local legacy=$1 mod mode enabled
  await shared_state '.whistle.enabled and .whistle.mode == "type" and .whistle.inert == null'
  click 420 340
  key ctrl+space
  await status '.overlays | any(tostring | contains("help"))'
  key Escape
  closed
  key ctrl+shift+space
  await shared_state '.whistle.mode == "whistle"'
  key i
  await shared_state '.whistle.mode == "type"'
  # The bundled copy edits only its own settings, including while disabled.
  for mode in off on; do
    action "nix-whistle.$mode" >/dev/null
    enabled=false
    if [[ $mode == on ]]; then enabled=true; fi
    await shared_state ".whistle.enabled == $enabled"
    jq -e ". == {enabled:$enabled, mods:{personal:false}}" "$HERDR_APP_HOME/whistle.json" >/dev/null
    cmp "$keys" "$root/original-keys.json"
  done
  # Preserve personal files but never activate alternate layouts.
  status '.layout == "main"'
  cmp "$keys" "$root/original-keys.json"
  if [[ -n $legacy ]]; then
    for mod in whistle whistle-ui; do diff -qr "$legacy/$mod" "$HERDR_APP_HOME/mods/$mod"; done
  fi
}
