# shellcheck shell=bash
# Uses the same two-pane session and fake gh as the merge popup.
test_prs_cli() {
  local space repo=example/project
  space=$(app status | jq -er .space)
  local -a scope=(--space "$space" --pane "$left" --repo "$repo")
  local -a revision=("${scope[@]}" --number 201 --head commit-1 --base commit-0)
  app commands | jq -e 'map(.name) | contains(["prs.status","prs.list","prs.inspect"])' >/dev/null
  action prs.status >"$evidence/closed.json"
  jq -e --arg left "$left" '.ok and .view == null and .selected.pane == $left' "$evidence/closed.json" >/dev/null
  [[ ! -s $HOME/requests ]]
  action prs.list "${scope[@]}" >"$evidence/list.json"
  jq -e '.open[0].number == 201 and .linked[0].number == 201' "$evidence/list.json" >/dev/null
  action prs.inspect "${revision[@]}" --page 1 >"$evidence/inspect.json"
  jq -e '.pr.number == 201 and .checks.state == "SUCCESS" and .readiness.rulesKnown and .changes.files[1].path == "ranking.ts"' "$evidence/inspect.json" >/dev/null
  if action prs.inspect "${scope[@]}" --number 201 --head stale --base commit-0 >"$evidence/stale.json"; then
    fail "Stale PR accepted"
  fi
  jq -e '.error | contains("changed")' "$evidence/stale.json" >/dev/null
  if action prs.list --space "$space" --repo example/other >"$evidence/wrong-repo.json"; then
    fail "Mismatched origin accepted"
  fi
  await whistle_pane "$left"
  action prs.status | jq -e '.view == null' >/dev/null
  shot reads-closed
  key shift+u p
  field panel
  key Return
  field prs
  await outlined cli-list 105 165 200 905 1280 24
  key g g
  await outlined cli-card 130 359 200 905 1280 37
  action prs.status >"$evidence/selected.json"
  jq -e '.view.page == "list" and .view.pr.number == 201 and .view.pr.head == "commit-1"' "$evidence/selected.json" >/dev/null
  action prs.inspect "${revision[@]}" >/dev/null
  action prs.status | jq -e --slurpfile previous "$evidence/selected.json" '.view == $previous[0].view' >/dev/null
  [[ ! -s $HOME/writes && ! -s $HOME/unexpected && ! -s $HOME/left.input && ! -s $HOME/right.input ]]
}
