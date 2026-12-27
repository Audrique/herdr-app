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
  printf '#!%s\n' "$BASH" >"$root/bin/gh"
  cat >>"$root/bin/gh" <<'GH'
set -eu
pr='{"url":"https://github.com/example/project/pull/42","number":42,"isDraft":false,"title":"Handle empty queries in the search parser","author":{"login":"maya"},"headRefName":"fix/empty-query","baseRefName":"main","state":"OPEN","headRefOid":"1234567","baseRefOid":"abcdef0","headRepository":{"nameWithOwner":"example/project"},"changedFiles":3,"additions":32,"deletions":8,"updatedAt":"2026-09-23T12:00:00Z","body":"Trim the query before tokenizing it. Empty input now returns an empty result without starting a search.","reviewDecision":"APPROVED","reviews":[{"author":{"login":"alex"},"state":"APPROVED","body":"The new whitespace cases look good."}],"statusCheckRollup":[{"name":"Unit tests","conclusion":"SUCCESS"},{"name":"Type check","conclusion":"SUCCESS"},{"context":"Preview build","state":"PENDING"}]}'
echo "$4" >>"$HOME/requests"
version=' -H X-GitHub-Api-Version: 2026-03-10'
settings() {
  echo '{"id":42,"full_name":"example/project","default_branch":"main","archived":false,"permissions":{"push":true,"admin":true},"allow_merge_commit":true,"allow_squash_merge":true,"allow_rebase_merge":false,"delete_branch_on_merge":true}'
}
case "$*" in
  'api --hostname github.com repos/example/project'"$version")
    settings
    echo policy >>"$HOME/policy"; exit ;;
  'api --hostname github.com graphql -f query=query('*'mergeQueue(branch: $branch)'*' -f owner=example -f name=project -f branch=main')
    echo '{"data":{"repository":{"nameWithOwner":"example/project","mergeQueue":null}}}'
    echo queue >>"$HOME/queue"; exit ;;
  'api --hostname github.com repos/example/project/pulls/42/merge-async'"$version"' --method PUT -f sha=1234567 -f merge_action=direct_merge -f merge_method=squash')
    [[ -f $HOME/stacked && ! -f $HOME/merged ]] || exit 98
    echo '{"status":"merged","details":{}}'
    echo merge >>"$HOME/merged"; exit ;;
  'api --hostname github.com repos/example/project/stacks'"$version"' --method POST -F pull_requests[]=42 -F pull_requests[]=68 -F pull_requests[]=71')
    [[ ! -f $HOME/created && ! -f $HOME/extend ]] || exit 98
    echo '{"number":5,"pull_requests":[{"number":42},{"number":68},{"number":71}]}'
    echo create >>"$HOME/created"; exit ;;
  'api --hostname github.com repos/example/project/stacks/7/add'"$version"' --method POST -F pull_requests[]=68 -F pull_requests[]=71')
    [[ -f $HOME/extend && ! -f $HOME/appended ]] || exit 98
    echo '{"number":7,"pull_requests":[{"number":57},{"number":42},{"number":68},{"number":71}]}'
    echo append >>"$HOME/appended"; exit ;;
  'api --hostname github.com graphql -f query=mutation('*)
    [[ $* == *'event: COMMENT'* && $* == *'startLine: 1, startSide: LEFT'* &&
       $* == *'line: 2, side: LEFT'* && $* == *'note0=test whitespace only input'* ]] || exit 98
    echo '{"data":{"addPullRequestReview":{"pullRequestReview":{"id":"fixture","state":"COMMENTED"}}}}'
    echo review >>"$HOME/reviews"; exit ;;
  'api --hostname github.com graphql -f query=query HerdrPull('*)
    [[ $* == *'number url id headRefOid baseRefOid'* && $* == *' -f owner=example -f name=project -F number='* ]] || exit 98
    number=${!#}
    number=${number#number=}
    [[ $number == 99 || $number == 42 || $number == 68 ]] || exit 98 ;;
  'api --hostname github.com repos/example/project/pulls/50'[12]"$version")
    number=${4##*/}
    base=abcdef0
    if [[ -s $HOME/batch-writes ]]; then base=merged501; fi
    jq --argjson n "$number" --arg base "$base" '{number:$n,html_url:"https://github.com/example/project/pull/\($n)",title,draft:false,changed_files:.changedFiles,additions,deletions,state:"open",mergeable:true,mergeable_state:"clean",head:{repo:{full_name:"example/project"},ref:"batch-\($n)",sha:"head\($n)"},base:{ref:"main",sha:$base}}' <<<"$pr"
    exit ;;
  'api --hostname github.com repos/example/project/pulls/50'[12]'/merge'"$version"' --method PUT -f sha=head50'[12]' -f merge_method=squash')
    number=${4%/merge}; number=${number##*/}
    [[ $* == *"sha=head$number "* && -f $HOME/batch ]] || exit 98
    echo "$number" >>"$HOME/batch-writes"
    sleep .5
    printf '{"merged":true,"sha":"merged%s"}\n' "$number"; exit ;;
  'api --hostname github.com graphql '*)
    if [[ -f $HOME/batch ]]; then
      jq '{data:{repository:{pullRequests:{nodes:[(501,502) as $n | {
        number:$n,url:"https://github.com/example/project/pull/\($n)",title,author,headRepository,state,
        headRefName:"batch-\($n)",headRefOid:"head\($n)",baseRefName,baseRefOid,stackEntry:null,
        mergeable:"MERGEABLE",mergeStateStatus:"CLEAN",isDraft:false,updatedAt,additions,deletions,changedFiles
      }],pageInfo:{hasNextPage:false,endCursor:null}}}}}' <<<"$pr"
      exit
    fi
    if [[ -f $HOME/long-stack ]]; then
      [[ $* == *'stackEntry { position stack { number size baseRefName } }'* ]] || exit 98
      jq '{data:{repository:{pullRequests:{
        nodes:[range(100;0;-1) as $i | {
          number:(200+$i),url:"https://github.com/example/project/pull/\(200+$i)",
          title:"Search rollout, part \($i)",author,headRepository,state,
          headRefName:(if $i==100 then "review" else "rollout-\($i)" end),
          baseRefName:(if $i==1 then "main" else "rollout-\($i-1)" end),
          headRefOid:"commit-\($i)",baseRefOid:"commit-\($i-1)",
          stackEntry:(if $i<=98 then {position:$i,stack:{number:20,size:98,baseRefName:"main"}} else null end),
          mergeable:"MERGEABLE",mergeStateStatus:"CLEAN",isDraft:false,updatedAt,additions,deletions,changedFiles
        }],pageInfo:{hasNextPage:false,endCursor:null}}}}}' <<<"$pr"
      exit
    fi
    jq '{data:{repository:{pullRequests:{nodes:[. | .number=99 | .url="https://github.com/example/project/pull/99" | .headRefName="feature" | .title="Review search results" | .isDraft=true | .changedFiles=103],pageInfo:{hasNextPage:false,endCursor:null}}}}}' <<<"$pr"
    echo list >>"$HOME/lists"; exit ;;
  'api --hostname github.com repos/example/project/pulls/42'"$version"|'api --hostname github.com repos/example/project/pulls/57'"$version"|\
  'api --hostname github.com repos/example/project/pulls/99'"$version"|'api --hostname github.com repos/example/project/pulls/68'"$version"|'api --hostname github.com repos/example/project/pulls/71'"$version")
    number=${4##*/} ;;
esac
if [[ -n ${number:-} ]]; then
  case $number in
    42) echo view >>"$HOME/views"; position=1 ;;
    99)
      pr=$(jq '.number=99 | .headRefName="feature" | .title="Review search results" | .isDraft=true | .changedFiles=103 | .additions=103 | .deletions=103' <<<"$pr") ;;
    57)
      pr=$(jq '.number=57 | .title="Show recent searches in the command menu" | .isDraft=true | .headRefName="feat/history" | .additions=76 | .deletions=14 | .changedFiles=5' <<<"$pr")
      echo link >>"$HOME/links" ;;
    68)
      pr=$(jq '.number=68 | .title="Parse quoted search terms" | .headRefName="search/quotes" | .baseRefName="fix/empty-query" | .baseRefOid="1234567" | .headRefOid="2345678" | .body="Keep quoted phrases together when splitting the query." | .additions=48 | .deletions=6 | .changedFiles=2' <<<"$pr")
      position=2 ;;
    71)
      pr=$(jq '.number=71 | .title="Suggest completions for phrases" | .headRefName="search/suggestions" | .baseRefName="search/quotes" | .baseRefOid="2345678" | .headRefOid="3456789" | .isDraft=true | .additions=62 | .deletions=11 | .changedFiles=4' <<<"$pr")
      position=3 ;;
  esac
  pr=$(jq '.url="https://github.com/example/project/pull/\(.number)"' <<<"$pr")
  if [[ $4 == graphql ]]; then
    if [[ $number == 99 && $* == *reviewDecision* ]]; then
      pr=$(jq '
        .statusCheckRollup = [range(1;101) | {name:"Test \(.)",conclusion:"SUCCESS"}] |
        .reviews = [range(1;101) | {author:{login:"alex"},state:"COMMENTED",body:"Review \(.) of the search results."}]
      ' <<<"$pr")
    fi
    jq '{data:{repository:{pullRequest:{
      number,url,headRefOid,baseRefOid,id:"pr-id",reviewDecision,
      reviews:{totalCount:(.reviews|length),nodes:.reviews},
      commits:{nodes:[{commit:{oid:.headRefOid,statusCheckRollup:{
        contexts:{nodes:.statusCheckRollup,totalCount:(.statusCheckRollup|length)}
      }}}]}
    }}}}' <<<"$pr"
    exit
  fi
  if [[ -f $HOME/created && ! -f $HOME/extend ]]; then
    echo "$number" >>"$HOME/create-read-back"
    if [[ -n ${position:-} ]]; then
      pr=$(jq --argjson pos "$position" '.stack={number:5,position:$pos,size:3,base:{ref:"main"}}' <<<"$pr")
    fi
  elif [[ -f $HOME/stacked && -n ${position:-} ]]; then
    pr=$(jq --argjson pos "$position" '.isDraft=false | .stack={number:7,position:$pos,size:3,base:{ref:"main"}}' <<<"$pr")
  elif [[ -f $HOME/extend && ! -f $HOME/stacked ]]; then
    case $number in
      57) pr=$(jq '.headRefOid="abcdef0" | .baseRefOid="1111111" | .isDraft=false' <<<"$pr"); position=1 ;;
      42) pr=$(jq '.baseRefName="feat/history"' <<<"$pr"); position=2 ;;
      68) position=3 ;;
      71) position=4 ;;
    esac
    if [[ -f $HOME/appended ]]; then
      size=4
      echo "$number" >>"$HOME/append-read-back"
    else
      size=2
    fi
    if ((position <= size)); then
      pr=$(jq --argjson pos "$position" --argjson size "$size" '.stack={number:7,position:$pos,size:$size,base:{ref:"main"}}' <<<"$pr")
    fi
  fi
  if [[ $number == 42 && -f $HOME/merged ]]; then
    pr=$(jq '.merged=true' <<<"$pr")
    touch "$HOME/merge-read-back"
  fi
  jq '{number,html_url:.url,title,body,user:.author,draft:.isDraft,merged,state:(if .merged then "closed" else "open" end),mergeable:true,mergeable_state:"clean",head:{repo:{full_name:.headRepository.nameWithOwner},ref:.headRefName,sha:.headRefOid},base:{ref:.baseRefName,sha:.baseRefOid},changed_files:.changedFiles,additions,deletions,updated_at:.updatedAt,stack}' <<<"$pr"
  exit
fi
case "$*" in
  'api --hostname github.com repos/example/project/pulls/99/files?per_page=100&page='[12])
    jq -nc --arg page "${4##*=}" '
      [if $page == "1" then
         (["author","category","date","file","language","license","path","project","size","status"][] as $name
         | ["analyze","compile","format","highlight","index","match","normalize","parse","rank","render"][] as $verb
         | "src/search/filters/\($name)/\($verb).ts")
       else "tests/search/parser.test.ts","tests/search/ranking.test.ts","tests/search/results.test.ts"
       end | {filename: .,status:"modified",additions:1,deletions:1,patch:"@@ -1,3 +1,3 @@\n export function matches(value: string) {\n-  return value.length > 0;\n+  return value.trim().length > 0;\n }"}]
      | map(if .filename == "src/search/filters/author/compile.ts" then
          .patch = (["@@ -1,60 +1,60 @@", (range(1;60) | " const row\(.) = source.at(\(.));"),
                     "-return rows;","+return rows.sort();",
                     "@@ -201,60 +201,60 @@", (range(201;259) | " const line\(.) = buffer.at(\(.));"),
                     "-return result;","+return result.sort();"," }"] | join("\n"))
          | .additions = 2 | .deletions = 2
        else . end)' ;;
  'api --hostname github.com repos/example/project/issues/99/comments?per_page=100'|\
  'api --hostname github.com repos/example/project/pulls/99/comments?per_page=100'|\
  'api --hostname github.com repos/example/project/issues/68/comments?per_page=100'|\
  'api --hostname github.com repos/example/project/pulls/68/comments?per_page=100') echo '[]' ;;
  'api --hostname github.com repos/example/project/issues/42/comments?per_page=100')
    echo '[{"id":10,"user":{"login":"maya"},"created_at":"2026-09-22","body":"Ready for a second look. Added regression tests for tabs and blank lines."}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments?per_page=100')
    echo '[{"id":11,"user":{"login":"alex"},"created_at":"2026-09-23","body":"Can we skip tokenization for whitespace too?","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"},{"id":12,"in_reply_to_id":11,"user":{"login":"maya"},"created_at":"2026-09-23","body":"Yes, the early return covers both cases now.","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/files?per_page=100&page=1')
    echo '[{"filename":"src/parser.js","status":"modified","additions":5,"deletions":2,"patch":"@@ -1,6 +1,9 @@\n export function parse(input) {\n-  const tokens = tokenize(input);\n-  return tokens;\n+  const query = input.trim();\n+  if (!query) {\n+    return [];\n+  }\n+  return tokenize(query);\n }\n \n // Search helpers"},{"filename":"src/search/index.js","status":"modified","additions":6,"deletions":6,"patch":"@@ -1 +1 @@\n-parse(raw);\n+parse(input);\n@@ -21 +21 @@\n-search(raw);\n+search(input);"},{"filename":"tests/parser.test.js","status":"added","additions":21,"deletions":0,"patch":"@@ -0,0 +1 @@\n+testEmptyQuery();"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments --method POST -f body=reviewnotehjklx -f commit_id=1234567 -f path=src/parser.js -f side=RIGHT -F line=5')
    echo '{"id":12}'; echo post >>"$HOME/posts" ;;
  *) echo "$*" >>"$TMPDIR/unexpected-helper"; exit 97 ;;
esac
GH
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
  # bounds and minimum distance between the top and bottom edges.
  outlined() {
    shot "$1"
    python3 - "$evidence/$1.png" "$root/outline-colors.json" "${@:2}" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
top, bottom, length, *bounds = map(int, sys.argv[3:])
left, width, height = bounds or (905, 1280, 0)
edges = [y for y in range(top, bottom) if color * length in rgb[(width*y+left)*3:width*(y+1)*3]]
sys.exit(not edges or edges[-1] - edges[0] < height)
PY
  }
  # A toolbar click and a keyboard activation both land on the frame.
  # The visible frame loads the repository without activating a row.
  click 818 27 # PRs, first of five utilities at the fixture's 1280px width
  field panel
  await test -f "$HOME/lists"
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
  key Return
  field prs
  # The field can become active before the first GitHub page arrives.
  await outlined repository-heading 95 160 200
  key Return j
  await outlined folded-link 135 205 200
  key k Return
  key g g j
  await outlined prs-ready 125 320 200 905 1280 85
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  stored() { grep -qsF "$1" "$HERDR_APP_HOME"/data/prs/store-*.json; }
  sleep .5
  shot repository
  # Three entrances to this panel, including the toolbar and Shift+U p,
  # share the same fresh list after rediscovering the local checkout.
  [[ $(wc -l <"$HOME/lists") -eq 1 ]]
  if stored Branch; then return 1; fi
  # The link form owns TYPE. Back via arrows and a click must not fetch details.
  key shift+g k Return
  typing
  text hjklx
  key Escape
  field prs
  key Up
  await outlined link-back 46 80 20
  click 933 62
  await outlined repository-return 220 380 200
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  core label "$terminal" herdr.pr.42=https://github.com/example/project/pull/42 >/dev/null
  await stored Reported
  await test -f "$HOME/views"
  key shift+g k Return
  typing
  text 57
  shot link
  key Return
  await stored Pinned
  field prs
  files_verified() { [[ $(wc -l <"$HOME/views") -ge "$1" ]]; }
  await outlined linked-pr 180 520 200 905 1280 85
  click 1230 62 # Header refresh icon
  await files_verified 2
  sleep .5
  key g g
  await outlined expanded 95 160 200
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
  key g g j
  await outlined prs 135 310 200 905 1280 85
  key Return
  await files_verified 3
  sleep .5
  await outlined detail 230 280 110
  key Left
  await outlined overview 235 290 110 905 1280 32
  key shift+g k k k Return
  await outlined comments 110 150 200
  key g g
  await outlined comments-back 46 80 20
  key Return
  key Left Right Return
  await files_verified 4
  sleep .4
  await outlined changes 270 330 200
  click 988 261 # Overview
  await outlined pointer-overview 230 280 110
  click 1160 261 # Changes
  await outlined pointer-changes 270 330 200
  # The same f shortcut opens Changes from Overview, then opens the
  # inline browser for the selected file. Leave it without losing focus.
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "detail"'
  key f
  await outlined quick-changes 270 330 200
  key f
  await shared_state '."nix-whistle.pr-view".page == "browse"'
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "diff"'
  key Escape
  await outlined quick-return 270 330 200
  # Revisiting Changes must reuse the verified page, including its SHA
  # check. Count the fake CLI calls made by the native view.
  [[ $(grep -cF 'pulls/42/files?' "$HOME/requests") -eq 1 ]]
  [[ $(wc -l <"$HOME/views") -eq 4 ]]
  # The same selected file survives stacking the panel and restoring it.
  resize 520 640
  await outlined stacked-changes 330 610 200 269 520 48
  resize 1280 800
  await outlined changes-restored 270 330 200
  click 1000 315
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
  key k k
  await outlined patch-back 46 80 20
  key Return
  sleep .2
  key Return
  sleep .2
  field prs
  await outlined patch-return 705 749 200
  # Include context and a removed line. The selected range must be
  # saved on the old side without posting or typing into the terminal.
  key g g j j # Return to the first line after revisiting the header.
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
  await outlined review-local 110 155 200
  key j j j Return
  await outlined agent-confirm 110 155 200
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input && ! -f $HOME/reviews ]]
  key j Return
  await grep -q 'test whitespace only input' "$HOME/right.input"
  grep -q 'Address this review comment' "$HOME/right.input"
  stored "test whitespace only input"
  [[ ! -s $HOME/left.input && ! -f $HOME/reviews ]]
  await outlined sent-review 125 205 200
  key j j j j Return
  await outlined review-confirm 110 155 200
  [[ ! -f $HOME/reviews ]]
  key j Return
  await test -f "$HOME/reviews"
  range_cleared() { stored Reported && ! stored "test whitespace only input"; }
  await range_cleared
  key BackSpace
  await outlined visual-return 705 749 200
  key k
  key r
  await outlined review-tray 110 155 200
  key BackSpace
  await outlined review-return 705 749 200
  [[ ! -f $HOME/posts ]]
  key Down j j j Return
  sleep .5
  await outlined thread 140 155 200
  key g g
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
    if [[ $1 == panned ]]; then (( changed > 500 )); else (( changed == 0 )); fi
  }
  await patch_position restored
  key l
  await patch_position panned
  key h
  await patch_position unpanned
  # Page up lands on the hunk. One more k reaches Back. From the
  # first row, page down clamps to the last line even past the edge.
  key ctrl+u k
  await outlined page-back 46 80 20
  key Down ctrl+d j j k k k k i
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
  key g g
  await outlined edit-back 46 80 20
  key Return
  await outlined patch-draft 705 749 200
  key Escape
  await outlined file-return 270 330 200
  key g g
  await outlined changes-back 46 80 20
  key Return
  # Open the agent picker, then leave without starting a program.
  key shift+g k k Return
  await outlined agents 110 155 200
  key g g
  await outlined agents-back 46 80 20
  key Return
  key k Return
  typing
  key Escape
  field prs
  key j Return
  await outlined confirm 110 155 200
  key g g
  await outlined confirm-back 46 80 20
  [[ ! -f $HOME/posts ]]
  key Return
  await outlined edit-return 305 357 200
  key Return
  await outlined confirm-again 110 155 200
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
  key g g
  await outlined reentered-back 46 80 20
  key Return
  await outlined reentered-list 130 315 200 905 1280 85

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
    key shift+g Return
    await files_verified "$((views+1))"
    await stack_ready
    key g g j
    await outlined "$1" 130 225 200 905 1280 45
  }
  await stack_ready
  refresh_stack stack-list
  requests=$(wc -l <"$HOME/requests")
  key Return
  await outlined preview-stack 140 320 200 905 1280 90
  key ctrl+d
  await outlined stack-footer 580 667 200
  key ctrl+u
  await outlined stack-heading 110 155 200
  key Down j
  await outlined stack-middle 265 473 200 905 1280 90
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  key Return
  await outlined layer-overview 230 292 110
  key j
  await outlined stack-offer 285 369 200 905 1280 45
  key Return
  await outlined stack-current 265 473 200 905 1280 90
  resize 520 640
  await outlined narrow-stack 320 613 200 269 520 90
  resize 1280 800
  await outlined stack-restored 265 473 200 905 1280 90
  key g g
  await outlined stack-back 46 80 20
  key Return
  await outlined stack-offer-return 285 369 200 905 1280 45
  key Escape
  await outlined stack-middle-return 265 473 200 905 1280 90
  key k k k
  await outlined stack-first-back 46 80 20
  key Return
  await outlined stack-list-return 130 225 200 905 1280 45

  # Starting from the session list, create a native stack from the
  # three-layer preview. Inspecting and cancelling must remain local.
  key Return
  await outlined creation-preview 140 320 200 905 1280 90
  await shared_state '."nix-whistle.pr-view".action == "create"'
  requests=$(wc -l <"$HOME/requests")
  click 1200 62
  await outlined creation-confirm 110 155 200
  key Return
  await shared_state '."nix-whistle.pr-view".page == "stack"'
  [[ $(wc -l <"$HOME/requests") == "$requests" && ! -e $HOME/created ]]
  key shift+g Return
  await outlined create-recheck 110 155 200
  key shift+g Return
  await test -f "$HOME/created"
  members_read() { [[ -s $1 && $(sort -u "$1" | wc -l) == 4 ]]; }
  await members_read "$HOME/create-read-back"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await stack_ready
  cmp <(printf 'create\n') "$HOME/created"
  key g g j
  await outlined creation-list 130 292 200 905 1280 45
  key Return
  await outlined creation-result 140 370 200 905 1280 90
  await shared_state '."nix-whistle.pr-view" == {"page":"stack","lines":0}'
  key Escape
  await shared_state '."nix-whistle.pr-view".page == "list"'

  # Switch to an independent fixture with two existing layers. Previewing
  # all four stays local. Only the two additions go to the fake API.
  touch "$HOME/extend"
  refresh_stack addition-list
  requests=$(wc -l <"$HOME/requests")
  key Return
  await outlined addition-preview 140 320 200 905 1280 90
  await shared_state '."nix-whistle.pr-view".action == "extend"'
  key question
  opened help
  shot stack-guide
  key question
  closed
  click 1200 62 # Add to stack in the sticky header
  await outlined addition-confirm 110 155 200
  key Return
  opened_preview() { shared_state '."nix-whistle.pr-view".page == "stack"'; }
  await opened_preview
  [[ $(wc -l <"$HOME/requests") == "$requests" && ! -f $HOME/appended ]]
  key shift+g Return
  await outlined addition-recheck 110 155 200
  key shift+g Return
  await test -f "$HOME/appended"
  # A list is visible before the first refreshed response. Finish reading
  # all four members before changing the fixture for the next scenario.
  await members_read "$HOME/append-read-back"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await stack_ready
  cmp <(printf 'append\n') "$HOME/appended"
  # On a later refresh GitHub reports real stack membership. Opening
  # its map is still local and must not query any other PR.
  touch "$HOME/stacked"
  refresh_stack confirmed-list
  requests=$(wc -l <"$HOME/requests")
  click 981 175
  await outlined confirmed-stack 140 320 200 905 1280 90
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  await shared_state '."nix-whistle.pr-view".action == "merge"'
  key m
  await outlined stack-methods 110 155 200
  key shift+g k Return
  await shared_state '."nix-whistle.pr-view".page == "confirm-action"'
  await outlined stack-squash 110 155 200
  key Return Escape
  await opened_preview
  [[ ! -e $HOME/merged ]]
  key Escape
  await outlined confirmed-return 130 225 200 905 1280 45

  # Unlink the middle PR from its Overview inside the map. A new
  # preview must leave its layer out even while the label is still live.
  key Return
  await outlined confirmed-reopen 140 320 200 905 1280 90
  click 1050 350
  await outlined confirmed-layer 230 292 110
  key shift+g k Return
  await stored Hidden
  key g g j
  await outlined partial-list 130 225 200 905 1280 45
  requests=$(wc -l <"$HOME/requests")
  key Return
  await outlined partial-stack 140 320 200 905 1280 90
  [[ $(wc -l <"$HOME/requests") == "$requests" ]]
  # Sample the rail just below each badge, clear of the card and ring.
  # Layer 3 loses its connector, but layer 1 still leads to the base.
  rail_colors() { magick "$evidence/$1.png" -crop "16x28+922+$2" -format '%k' info:; }
  [[ $(rail_colors confirmed-stack 244) -gt 1 ]]
  [[ $(rail_colors partial-stack 244) -eq 1 ]]
  [[ $(rail_colors partial-stack 380) -gt 1 ]]
  key Escape
  await outlined partial-return 130 225 200 905 1280 45

  # Review the bottom PR through the native stack. Confirming once
  # must issue one SHA-pinned squash to the fake GitHub CLI.
  key Return
  await outlined merge-stack 140 320 200 905 1280 90
  key j Return
  await outlined merge-overview 230 292 110
  await shared_state '."nix-whistle.pr-view".action == "merge"'
  key question
  opened help
  shot overview-guide
  key Escape
  closed
  key m
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  await outlined merge-methods 110 155 200
  key Return # default Cancel
  await shared_state '."nix-whistle.pr-view".page == "detail"'
  # At this width the header must keep Merge, Review, Refresh and Close
  # inside the panel. Use Merge while stacked under the terminal.
  resize 520 640
  await outlined narrow-overview 330 613 80 269 520 0
  click 380 345
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  await outlined narrow-methods 369 509 150 269 520 18
  resize 1280 800
  await outlined merge-header 110 155 200
  # The fixture allows merge and squash with no queue. Squash is last.
  key shift+g k Return
  await outlined merge-confirm 110 155 200
  key Return
  await shared_state '."nix-whistle.pr-view".page == "merge"'
  [[ ! -f $HOME/merged ]]
  key shift+g k Return
  await outlined merge-recheck 110 155 200
  key shift+g Return
  await test -f "$HOME/merged"
  await shared_state '."nix-whistle.pr-view".page == "list"'
  await test -f "$HOME/merge-read-back"
  await stack_ready
  cmp <(printf 'merge\n') "$HOME/merged"
  cmp <(printf 'policy\npolicy\npolicy\npolicy\n') "$HOME/policy"
  cmp <(printf 'queue\nqueue\nqueue\nqueue\n') "$HOME/queue"
  shot merged

  # Browse and filter a 103-file PR. Preview the next batch without
  # committing the selection, then reopen it from cache and choose a file.
  key shift+g k k Return
  await outlined large-overview 230 292 110
  # Page through wrapped activity below the pinned title and tabs. A
  # jump to the last row skips checks and reviews we haven't measured.
  key ctrl+d
  await outlined large-check 470 770 200 905 1280 16
  key shift+g k
  await outlined large-footer 705 770 200 905 1280 27
  key ctrl+u
  await outlined large-review 265 420 200 905 1280 55
  key g g
  await outlined large-back 46 80 20
  key j
  await outlined large-summary 110 310 200 905 1280 95
  # The draft has no merge action and ignores m.
  key m
  await shared_state '."nix-whistle.pr-view" == {"page":"detail","lines":0}'
  key f
  await outlined large-changes 175 273 200 905 1280 42
  # The title and tabs stay pinned while a full page of files scrolls.
  # Click file 100, move to file 101 in the next batch, and return.
  key ctrl+d
  await outlined file-page 650 765 200 905 1280 40
  key shift+g
  await outlined more-files 713 765 200 905 1280 25
  key k
  await outlined last-file 630 723 200 905 1280 40
  click 1050 689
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
  key h
  await outlined pinned-tabs 141 201 110 905 1280 20
  key j
  await outlined first-file-return 175 273 200 905 1280 42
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
  key Escape
  await outlined large-return 360 485 200
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=1' "$HOME/requests") -eq 1 ]]
  [[ $(grep -cF 'pulls/99/files?per_page=100&page=2' "$HOME/requests") -eq 1 ]]
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]
  cmp <(printf 'post\n') "$HOME/posts"
  cleared() { stored Reported && ! stored reviewnote; }
  await cleared
  # Cold load on a different session. The checkout already has 98
  # GitHub layers plus two proposals. Opening the preview costs one query.
  local rollout
  touch "$HOME/long-stack"
  requests=$(wc -l <"$HOME/requests")
  action space.new --name Rollout --folder "$folder" --argv "$(argv rollout 'Search rollout')" >/dev/null
  await test -f "$HOME/rollout.input"
  rollout=$(app status | jq -er .focused_pane)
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
  key g g j
  # The virtual list may keep its heading in view or scroll it offscreen.
  # Both edges of the preview action fit above the first full card in either case.
  await outlined rollout-list 108 225 200 905 1280 58
  key Return
  await shared_state '."nix-whistle.pr-view".action == "extend"'
  await outlined rollout-preview 110 320 200 905 1280 148
  # The panel may still publish its cursor if a render runs out of time.
  # Check the selection in the actual frame at both ends of a full page.
  key ctrl+d
  await outlined rollout-page 525 765 200 905 1280 100
  key shift+g
  await outlined rollout-add 675 765 200 905 1280 40
  key Return
  await outlined rollout-confirm 110 155 200
  key Escape
  await outlined rollout-return 675 765 200 905 1280 40
  key ctrl+u
  await outlined rollout-up 110 345 200 905 1280 100
  # A card near the bottom can have the same outline as the first one.
  # Wait for the back button and heading to paint between them.
  key g g
  await outlined rollout-back-key 46 80 20
  key j
  await outlined rollout-heading 108 163 200 905 1280 25
  key j
  await outlined rollout-first 110 320 200 905 1280 148
  key Escape
  await outlined rollout-back 110 230 200 905 1280 45
  click 1050 168
  await opened_preview
  await outlined rollout-click 110 320 200 905 1280 148
  [[ $(wc -l <"$HOME/requests") -eq $((requests+1)) ]]
  [[ ! -s $HOME/rollout.input ]]
  # Two independent changes to the same base. The fake server advances it
  # only after the first write, and a second Enter cannot resubmit a batch.
  key x
  await whistle_pane "$rollout"
  touch "$HOME/batch"
  action space.new --name Batch --folder "$folder" --argv "$(argv batchpr 'Selected PRs')" >/dev/null
  await test -f "$HOME/batchpr.input"
  key shift+u p
  field panel
  key Return
  field prs
  await outlined batch-ready 95 160 200
  key v shift+g
  await shared_state '.["nix-whistle.pr-view"].pulls == 2'
  key m
  await shared_state '.["nix-whistle.pr-view"].action == "methods"'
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
for name, lo, hi in [("prs-frame", 700, 730), ("prs-ready", 85, 155), ("prs", 85, 155),
                     ("patch", 525, 565), ("draft", 0, 0)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    edges = [y for y in range(46, 770) if color * 200 in rgb[(1280*y+900)*3:1280*(y+1)*3]]
    if name == "draft":
        assert not edges, (name, edges)
    else:
        assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
PY
}
