# shellcheck shell=bash
# Sourced by the private driver. Exercise the actual editor and real /bin/sh;
# only the setup command itself is a fixture. No .envrc or trust changes.
# Wait for the script preview and Run & start button on the 1280x800 test
# display. The placeholder name can change as branches finish loading.
session_plan_visible() {
  shot "$1"
  local image=$evidence/$1.png
  [[ $(magick "$image" -crop '440x70+390+364' -colorspace Gray -threshold 75% -format '%[fx:mean>0.005]' info:) == 1 &&
     $(magick "$image" -crop '86x30+803+532' -colorspace Gray -threshold 75% -format '%[fx:mean>0.02]' info:) == 1 ]]
}

test_session_setup() {
  local file=$HERDR_APP_HOME/spaces.json
  mkdir "$HOME/demo project"
  # shellcheck disable=SC2016 # Expanded by the fixture when Desktop runs it.
  printf '#!%s\npwd >> "$HOME/attempts"\nif [[ ! -e "$HOME/ready" ]]; then echo "missing fixture" >&2; exit 42; fi\n' \
    "$BASH" >"$root/bin/prepare-demo"
  chmod +x "$root/bin/prepare-demo"
  key ctrl+space shift+s n
  opened nix-space-create
  text Demo
  key Return
  # shellcheck disable=SC2088 # Pass the tilde to Desktop, not Bash.
  text '~/demo project'
  key ctrl+space shift+g k i
  text 'prepare-demo'
  key Return
  text 'pwd > setup.cwd'
  shot setup-editor
  key ctrl+space shift+g Return
  closed
  jq -e '.[0].beforeSession == "prepare-demo\npwd > setup.cwd"' "$file" >/dev/null
  [[ ! -e $HOME/attempts ]]
  key s n
  opened nix-space-session
  await session_plan_visible setup-preview
  key Escape Escape
  closed
  [[ ! -e $HOME/attempts ]]

  key n
  opened nix-space-session
  await session_plan_visible setup-run
  key Return
  await test -s "$HOME/attempts"
  sleep .3
  shot setup-failed
  status '.overlays == ["nix-space-session"] and .focused_pane == null'
  [[ ! -e "$HOME/demo project/setup.cwd" ]]
  app ls | jq -e '.spaces == []' >/dev/null
  cmp <(printf '%s\n' "$HOME/demo project") "$HOME/attempts"
  touch "$HOME/ready"
  key Return
  closed
  await status '.focused_pane != null'
  cmp <(printf '%s\n' "$HOME/demo project") "$HOME/demo project/setup.cwd"
  app ls | jq -e --arg dir "$HOME/demo project" '[.spaces[] | select(.active and .folder==$dir and .name=="Demo-1")] | length == 1' >/dev/null
  # Creating a tab or directly invoking space.new bypasses the saved plan.
  action tab.new --argv '["bash","--norc"]' >/dev/null
  action space.new --name Native --folder "$HOME/demo project" --argv '["bash","--norc"]' >/dev/null
  cmp <(printf '%s\n' "$HOME/demo project" "$HOME/demo project") "$HOME/attempts"
  shared_state '."nix-whistle.projects" | all(has("beforeSession") | not)'
}
