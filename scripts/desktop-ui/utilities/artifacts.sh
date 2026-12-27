# shellcheck shell=bash
# Real GPUI controls on the driver's private display. Only synthetic reports.
test_artifacts() {
  local left repo=$HOME/agent-artifacts folder=$HOME/project file=$HERDR_APP_HOME/data/automations/rules.json
  for mod in artifacts tasks automations automation-runner; do
    app check "$HERDR_APP_HOME/mods/$mod"
  done
  [[ ! -e $repo && ! -e $file ]]
  mkdir -p "$folder" "$(dirname "$file")"
  git init -q "$repo"
  mkdir -p "$repo/scheduled/"{flights,backup}
  jq -n --arg folder "$folder" '{version:1,rules:[{
    id:"flights",revision:"r1",name:"Lisbon fare watch",prompt:"Compare fares",cwd:$folder,
    trigger:{kind:"days",every:1,start:"2026-01-01",time:"09:00"},since:0,enabled:false,history:[],
    agent:"codex",model:"",effort:"",command:"",stop:""
  }]}' >"$file"
  cat >"$repo/scheduled/flights/20261220T080000Z--early.md" <<'EARLY'
---
schema: scheduled/v1
task_id: flights
task: Fare watch
run_id: early
started_at: "2026-12-20T08:00:00Z"
metric: Lowest return fare
value: 168
unit: EUR
target: 150
---

# Brussels → Lisbon

## Conclusion
The cheapest return costs €168.
## What changed
This is the first check.
## Evidence
The fare includes a cabin bag.
## Next check
Check for fares under €150.
EARLY
  cat >"$repo/scheduled/flights/20261221T080000Z--late.md" <<'LATE'
---
schema: scheduled/v1
task_id: flights
task: Lisbon fare watch
run_id: late
started_at: "2026-12-21T08:00:00Z"
previous_run_id: early
metric: Lowest return fare
value: 136
unit: EUR
target: 150
---

# Brussels → Lisbon

12–16 May 2027 · Nonstop return · 1 adult

## Conclusion
The early flight is €14 under target.

## What changed
The 08:20 fare fell €32 overnight. It includes a cabin bag.

## Evidence
| Outbound | Return | Total |
| --- | --- | --- |
| 08:20 | 18:40 | €136 |
| 12:45 | 19:25 | €174 |

## Next check
Check the total before booking.
LATE
  cat >"$repo/scheduled/backup/20261220T120000Z--daily.md" <<'BACKUP'
---
schema: scheduled/v1
task_id: backup
task: Backup check
run_id: daily
started_at: "2026-12-20T12:00:00Z"
---

# Backup storage

## Conclusion
The backup disk is full.
## What changed
No previous report is available.
## Evidence
The backup needs 2 GB. The disk has no free space.
## Next check
After you free 2 GB, run the backup again.
BACKUP
  action space.new --name Research --folder "$folder" --argv "$(argv left 'Scheduled task reports')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  key ctrl+space
  await whistle_pane "$left"
  key shift+u r
  field panel
  await utility_outline artifacts-frame 700 730
  key Return
  field artifacts
  await utility_outline artifacts-load 48 65 90
  key Return
  await utility_outline all-briefs 80 89 123
  key k i
  field artifacts
  key Return
  await utility_outline flight-detail 88 106 90
  key shift+g j
  await utility_outline brief-end 25 61
  key h
  await utility_outline artifacts-return 80 89 123
  key j
  await utility_outline select-backup 80 89 211
  key l
  await utility_outline backup-detail 64 74 90
  key Escape x
  await whistle_pane "$left"

  key shift+u t
  field panel
  key Return
  field tasks
  await utility_outline navigate-tasks 48 65
  key shift+g Return
  await utility_outline flight-task 48 65 90
  key j j j
  await utility_outline task-artifacts 48 65 250
  key Return
  await utility_outline task-briefs 80 89 123
  # Clicking the first report opens the same detail as the global list.
  click 1010 154
  await utility_outline task-flight-detail 88 106 90
  key Escape Escape
  await utility_outline flight-task-return 48 65 250
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input && ! -s $root/unexpected-helper ]]
  [[ $(find "$repo/scheduled" -name '*.md' | wc -l) == 3 ]]
  [[ -z $(git -C "$repo" ls-files) ]]
}
