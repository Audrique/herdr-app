# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.
prepare_upgrade() {
  local legacy=$1 home=$HERDR_APP_HOME mods=$HERDR_APP_HOME/mods mod
  local stale=00000000000000000000000000000000-field-outline.js
  local record=$home/installed-addons.json
  for mod in ci-dash recap herdr-md whistle whistle-ui; do [[ ! -e $mods/$mod ]]; done
  for mod in nix-whistle nix-whistle-ui; do
    test -s "$mods/$mod/LICENSE"
    app check "$mods/$mod"
  done
  app check "$mods/sheet-tabs"
  action space.new --name Upgrade --argv "$(argv left 'Upgrade fixture')" >/dev/null
  await test -f "$HOME/left.input"
  action layout.select --stack panel-body --child changes >/dev/null
  action layout.show --id panel >/dev/null
  action layout.resize --id sidebar --px 302 >/dev/null
  stop_desktop

  # Reproduce an old Nix basename and two retired add-ons. One has personal edits.
  for mod in nix-space-{create,edit,remove,session}; do
    mv "$mods/$mod/field-outline.js" "$mods/$mod/$stale"
  done
  for mod in ci-dash recap; do
    mkdir "$mods/$mod"
    cp "$mods/nix-whistle/LICENSE" "$mods/$mod/"
  done
  printf 'personal\n' >"$mods/ci-dash/local.txt"
  jq --arg stale "$stale" 'with_entries(if (.key | startswith("nix-space-")) then
    .value |= (.[$stale] = .["field-outline.js"] | del(.["field-outline.js"])) else . end) |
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
    jq '(.children[] | select(.id=="work").children) += [
      {id:"whistle-anchor", type:"block", size:{px:0}, content:{mod:"whistle"}},
      {id:"whistle-bar", type:"block", size:{px:22}, content:{mod:"whistle-ui"}}
    ]' "$root/personal.json" >"$home/layouts/legacy-whistle.json"
  fi
  start_desktop
  for mod in nix-space-{create,edit,remove,session}; do
    [[ -s $mods/$mod/field-outline.js && ! -e $mods/$mod/$stale ]]
    app check "$mods/$mod"
  done
  [[ ! -e $mods/recap && $(<"$mods/ci-dash/local.txt") == personal ]]
  jq -e 'has("ci-dash") or has("recap") | not' "$record" >/dev/null
  [[ ! -e $mods/nix-whistle/LICENSE && ! -e $mods/nix-whistle-ui/LICENSE ]]
  [[ $(<"$mods/nix-whistle/.local") == hidden && -d $mods/nix-whistle-ui/.empty ]]
  cmp "$home/settings.json" "$root/settings.json"
  cmp "$home/layouts/personal.json" "$root/personal.json"
  jq -e '.nodes.sidebar.size.px == 302 and .nodes.panel.hidden == false and .nodes["panel-body"].active == "changes"' \
    "$home/layouts/.state/main.json" >/dev/null
}

test_upgrade() {
  local legacy=$1 mod mode enabled
  await shared_state '."whistle.copies"["nix-whistle"] != null and (."whistle.copies" | has("whistle") | not)'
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
  action layout.switch --name personal >/dev/null
  await status '.layout == "personal"'
  cmp "$keys" "$root/original-keys.json"
  if [[ -n $legacy ]]; then
    for mod in whistle whistle-ui; do diff -qr "$legacy/$mod" "$HERDR_APP_HOME/mods/$mod"; done
    action layout.switch --name legacy-whistle >/dev/null
    await shared_state '."whistle.copies".whistle != null'
    key alt+shift+w
    await shared_state '.whistle.mode == "whistle"'
    key alt+shift+w
    await shared_state '.whistle.mode == "type"'
  fi
}
