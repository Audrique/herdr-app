# shellcheck shell=bash
# Uses the same two-pane session and fake gh as the merge popup.
test_prs_cli() {
  local space repo=example/project
  space=$(app status | jq -er .space)
  local -a scope=(--space "$space" --pane "$left" --repo "$repo")
  local -a revision=("${scope[@]}" --number 201 --head commit-1 --base commit-0)
  app commands | jq -e 'map(.name) | contains(["prs.status","prs.list","prs.inspect","prs.open"])' >/dev/null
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
  action space.new --name Other --folder "$folder" --argv "$(argv elsewhere 'Another session')" >/dev/null
  await test -f "$HOME/elsewhere.input"
  local other
  other=$(app status | jq -er .focused_pane)
  await whistle_pane "$other"
  if action prs.open "${revision[@]}" --view file --path missing.ts >"$evidence/missing.json"; then
    fail "Missing file accepted"
  fi
  jq -e '.error | contains("not found")' "$evidence/missing.json" >/dev/null
  await whistle_pane "$other"
  action prs.open "${revision[@]}" >"$evidence/opened.json"
  jq -e '.changed and .view == "overview"' "$evidence/opened.json" >/dev/null
  field prs
  cli_page() {
    action prs.status | jq -e --arg p "$1" --arg s "$space" '.selected.space == $s and .view.page == $p and .view.pr.number == 201' >/dev/null
  }
  await cli_page detail
  shot cli-overview
  action prs.open "${revision[@]}" --view changes >"$evidence/changes.json"
  await cli_page files
  shot cli-changes
  action prs.open "${revision[@]}" --view file --path ranking.ts >"$evidence/file.json"
  await cli_page diff
  key shift+g
  action prs.status >"$evidence/last-line.json"
  jq -e '.view.file == "ranking.ts" and .view.line.line == 2' "$evidence/last-line.json" >/dev/null
  shot cli-diff
  action prs.open "${revision[@]}" --view file --path ranking.ts | jq -e '.changed == false' >/dev/null
  action prs.status | jq -e --slurpfile previous "$evidence/last-line.json" '.view == $previous[0].view' >/dev/null
  key Escape
  await cli_page files
  key Escape
  await cli_page detail
  local -a pull=("${scope[@]}" --number 201)
  action prs.unlink "${pull[@]}" | jq -e '.linked == false' >/dev/null
  action prs.list "${scope[@]}" | jq -e '.linked == []' >/dev/null
  action prs.link "${revision[@]}" | jq -e '.linked' >/dev/null
  action prs.draft "${revision[@]}" --path ranking.ts --line 2 --body "Check an empty result" >"$evidence/draft.json"
  local note
  note=$(jq -er .draft.id "$evidence/draft.json")
  action prs.drafts "${pull[@]}" --id "$note" | jq -e '.drafts[0].anchor.line == 2' >/dev/null
  key r
  await cli_page review
  await outlined cli-review 81 155 200
  if action prs.discard "${pull[@]}" --id "$note" --previous "wrong" >"$evidence/changed.json"; then
    fail "Discarded a changed draft"
  fi
  action prs.draft "${revision[@]}" --id "$note" --previous "Check an empty result" --body "Cover empty results" >/dev/null
  action prs.drafts "${pull[@]}" | jq -e '.drafts[0].body == "Cover empty results" and .drafts[0].anchor.path == "ranking.ts"' >/dev/null
  shot cli-edited
  action prs.discard "${pull[@]}" --id "$note" --previous "Cover empty results" | jq -e --arg note "$note" '.discarded == $note' >/dev/null
  action prs.drafts "${pull[@]}" | jq -e '.drafts == []' >/dev/null
  key Escape
  await cli_page detail
  [[ ! -s $HOME/elsewhere.input ]]
  [[ ! -s $HOME/writes && ! -s $HOME/unexpected && ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  echo cli-review >"$HOME/case"
  local token
  note=$(action prs.draft "${revision[@]}" --body "Check empty results" | jq -er .draft.id)
  action prs.draft "${revision[@]}" --path ranking.ts --line 2 --body "Cover the fallback" >/dev/null
  token=$(action prs.preview "${revision[@]}" --action review | jq -er .token)
  action prs.cancel "${scope[@]}" --token "$token" | jq -e '.state == "cancelled"' >/dev/null
  if action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/cancelled.json"; then
    fail "Cancelled preview was executed"
  fi
  action prs.preview "${revision[@]}" --action handoff >"$evidence/handoff.json"
  token=$(jq -er '.preview.recipient.address as $agent | select($agent != .terminal and .preview.keepsDrafts) | .token' "$evidence/handoff.json")
  [[ ! -s $HOME/writes && ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  action prs.confirm "${scope[@]}" --token "$token" --confirm true | jq -e '.state == "handed-off" and .kept == 2' >/dev/null
  await grep -q "Cover the fallback" "$HOME/right.input"
  [[ ! -s $HOME/writes && ! -s $HOME/left.input ]]
  token=$(action prs.preview "${revision[@]}" --action comment --id "$note" | jq -er .token)
  action prs.confirm "${scope[@]}" --token "$token" --confirm true | jq -e '.state == "posted" and .published == 1' >/dev/null
  if action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/repeated.json"; then
    fail "Repeated confirmation succeeded"
  fi
  action prs.result "${scope[@]}" --token "$token" | jq -e '.state == "posted"' >/dev/null
  action prs.drafts "${pull[@]}" | jq -e '.drafts | length == 1' >/dev/null
  token=$(action prs.preview "${revision[@]}" --action review | jq -er .token)
  action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/posted.json"
  jq -e '.state == "posted" and .published == 1' "$evidence/posted.json" >/dev/null
  action prs.drafts "${pull[@]}" | jq -e '.drafts == []' >/dev/null
  [[ $(cat "$HOME/writes") == $'comment\nreview' && ! -s $HOME/unexpected && ! -s $HOME/left.input ]]
  echo 3 >"$HOME/stack-size"
  echo cli-create >"$HOME/case"
  action prs.link "${scope[@]}" --number 202 >/dev/null
  action prs.link "${scope[@]}" --number 203 >/dev/null
  local plan targets
  for plan in create append; do
    echo "cli-$plan" >"$HOME/case"
    action prs.stack "${scope[@]}" --number 202 >"$evidence/$plan.json"
    targets=$(jq -cer --arg plan "$plan" '.proposal | select(.action == $plan) | .targets' "$evidence/$plan.json")
    token=$(action prs.preview "${scope[@]}" --action "$plan" --targets "$targets" | jq -er .token)
    action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/$plan-result.json"
    jq -e --arg plan "$plan" '.stack == 20 and (if $plan == "create" then .state == "created" and .added == 3 else .state == "appended" and .added == 1 end)' "$evidence/$plan-result.json" >/dev/null
  done
  [[ $(cat "$HOME/writes") == $'comment\nreview\ncli-create\ncli-append' && ! -s $HOME/unexpected ]]
  # Same fake 24-layer stack and outcomes as the keyboard and click suite.
  echo 24 >"$HOME/stack-size"
  local -a stack=("${scope[@]}" --action merge --number 224 --head commit-24 --base commit-23)
  local scenario method state
  for scenario in queue lost mismatch rejection; do
    echo "$scenario" >"$HOME/case"
    method=squash
    if [[ $scenario == queue ]]; then method=queue; fi
    action prs.preview "${stack[@]}" --method "$method" >"$evidence/$scenario-preview.json"
    token=$(jq -er 'select((.preview.open | length) == 24) | .token' "$evidence/$scenario-preview.json")
    if [[ $scenario == rejection ]]; then
      if action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/rejected.json"; then
        fail "Rejected merge reported success"
      fi
      jq -e '.state == "failed" and .error == "Required review missing"' "$evidence/rejected.json" >/dev/null
      continue
    fi
    action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/$scenario-result.json"
    state=pending
    if [[ $scenario == queue ]]; then state=queued; fi
    jq -e --arg state "$state" '.state == $state and (.layers|length) == 24' "$evidence/$scenario-result.json" >/dev/null
    touch "$HOME/resolve-$scenario"
    action prs.result "${scope[@]}" --token "$token" >"$evidence/$scenario-verified.json"
    jq -e '.state == "merged" and all(.layers[]; .state == "Merged")' "$evidence/$scenario-verified.json" >/dev/null
  done
  [[ $(tail -n 4 "$HOME/writes") == $'queue\nlost\nmismatch\nrejection' && $(wc -l <"$HOME/writes") == 8 && ! -s $HOME/unexpected ]]
  echo 3 >"$HOME/stack-size"
  echo cli-close >"$HOME/case"
  targets=$(action prs.list "${scope[@]}" | jq -cer '[.open[] | {number,head,base}] | sort_by(.number)')
  token=$(action prs.preview "${scope[@]}" --action close --targets "$targets" | jq -er .token)
  action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/closed-batch.json"
  jq -e '.state == "closed" and [.layers[].number] == [201,202,203] and all(.layers[]; .state == "Closed")' "$evidence/closed-batch.json" >/dev/null
  echo cli-batch >"$HOME/case"
  action prs.preview "${scope[@]}" --action merge --method squash --targets "$targets" >"$evidence/batch-preview.json"
  token=$(jq -er 'select([.preview.independent[].number] == [201,202,203]) | .token' "$evidence/batch-preview.json")
  if action prs.confirm "${scope[@]}" --token "$token" --confirm true >"$evidence/partial.json"; then
    fail "Partial batch reported success"
  fi
  jq -e '.state == "partial" and [.layers[].state] == ["Merged","Failed","Not sent"]' "$evidence/partial.json" >/dev/null
  if action prs.result "${scope[@]}" --token "$token" >"$evidence/partial-read.json"; then
    fail "Reading a partial batch reported success"
  fi
  diff -u <(jq -S . "$evidence/partial.json") <(jq -S . "$evidence/partial-read.json")
  [[ $(tail -n 5 "$HOME/writes" | cut -d/ -f5) == $'201\n202\n203\n201\n202' && $(wc -l <"$HOME/writes") == 13 && ! -s $HOME/unexpected ]]
}
