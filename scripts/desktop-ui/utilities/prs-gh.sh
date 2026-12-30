# shellcheck shell=bash
# Installed only in the isolated PR test. Any unexpected request fails closed.
set -eu
pr='{"url":"https://github.com/example/project/pull/42","number":42,"isDraft":false,"title":"Handle empty queries in the search parser","author":{"login":"maya"},"headRefName":"fix/empty-query","baseRefName":"main","state":"OPEN","headRefOid":"1234567","baseRefOid":"abcdef0","headRepository":{"nameWithOwner":"example/project"},"changedFiles":3,"additions":32,"deletions":8,"updatedAt":"2026-09-23T12:00:00Z","body":"Trim the query before tokenizing it. Empty input now returns an empty result without starting a search.","reviewDecision":"APPROVED","statusCheckRollup":[{"name":"Unit tests","conclusion":"SUCCESS"},{"name":"Type check","conclusion":"SUCCESS"},{"context":"Preview build","state":"PENDING"}]}'
echo "$4" >>"$HOME/requests"
version=' -H X-GitHub-Api-Version: 2026-03-10'
settings() {
  echo '{"id":42,"full_name":"example/project","default_branch":"main","archived":false,"permissions":{"push":true,"admin":true},"allow_merge_commit":true,"allow_squash_merge":true,"allow_rebase_merge":false,"delete_branch_on_merge":true}'
}
case "$*" in
  'api --hostname github.com repos/example/project'"$version")
    if [[ -f $HOME/hold-options ]]; then
      touch "$HOME/options-started"
      for _ in {1..100}; do
        [[ ! -f $HOME/hold-options ]] && break
        sleep .1
      done
      [[ ! -f $HOME/hold-options ]] || exit 98
    fi
    settings
    echo policy >>"$HOME/policy"; exit ;;
  'api --hostname github.com graphql -f query=query('*'mergeQueue(branch: $branch)'*' -f owner=example -f name=project -f branch=main')
    echo '{"data":{"viewer":{"id":"user-1"},"repository":{"id":"repo-1","nameWithOwner":"example/project","viewerDefaultMergeMethod":"SQUASH","mergeCommitAllowed":true,"squashMergeAllowed":true,"rebaseMergeAllowed":false,"mergeQueue":null,"ref":{"refUpdateRule":null,"rules":{"nodes":[],"pageInfo":{"hasNextPage":false}}}}}}'
    echo queue >>"$HOME/queue"; exit ;;
  'api --hostname github.com repos/example/project/pulls/42/merge-async'"$version"' --include --method PUT -f sha=1234567 -f merge_action=direct_merge -f merge_method=squash')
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
    number=${12}
    number=${number#number=}
    if [[ -f $HOME/batch && ( $number == 501 || $number == 502 ) ]]; then
      base=abcdef0
      if [[ -s $HOME/batch-writes ]]; then base=merged501; fi
      jq -n --argjson n "$number" --arg base "$base" '{data:{repository:{pullRequest:{
        number:$n,url:"https://github.com/example/project/pull/\($n)",headRefOid:"head\($n)",baseRefOid:$base,
        commits:{nodes:[{commit:{oid:"head\($n)",statusCheckRollup:{
          state:(if $n==501 then "PENDING" else "SUCCESS" end),contexts:{nodes:[],totalCount:0}
        }}}]}
      }}}}'
      exit
    fi
    [[ $number == 99 || $number == 42 || $number == 68 ]] || exit 98 ;;
  'api --hostname github.com repos/example/project/pulls/50'[12]"$version")
    number=${4##*/}
    base=abcdef0
    if [[ -s $HOME/batch-writes ]]; then base=merged501; fi
    jq --argjson n "$number" --arg base "$base" '{number:$n,html_url:"https://github.com/example/project/pull/\($n)",title:(if $n==501 then .title else "Remember recent filters" end),draft:false,changed_files:.changedFiles,additions,deletions,state:"open",mergeable:true,mergeable_state:(if $n==501 then "unstable" else "clean" end),head:{repo:{full_name:"example/project"},ref:"batch-\($n)",sha:"head\($n)"},base:{ref:"main",sha:$base}}' <<<"$pr"
    exit ;;
  'api --hostname github.com repos/example/project/pulls/50'[12]'/merge'"$version"' --include --method PUT -f sha=head50'[12]' -f merge_method=squash')
    number=${4%/merge}; number=${number##*/}
    [[ $* == *"sha=head$number "* && -f $HOME/batch ]] || exit 98
    echo "$number" >>"$HOME/batch-writes"
    sleep .5
    printf '{"merged":true,"sha":"merged%s"}\n' "$number"; exit ;;
  'api --hostname github.com graphql -f query=query HerdrReadScope('*)
    echo '{"data":{"viewer":{"id":"user-1"},"repository":{"id":"repo-1","nameWithOwner":"example/project"}}}'
    exit ;;
  'api --hostname github.com graphql '*)
    if [[ -f $HOME/batch ]]; then
      jq '{data:{viewer:{id:"user-1"},repository:{id:"repo-1",nameWithOwner:"example/project",pullRequests:{nodes:[(501,502) as $n | {
        number:$n,url:"https://github.com/example/project/pull/\($n)",title:(if $n==501 then .title else "Remember recent filters" end),author,headRepository,state,
        headRefName:"batch-\($n)",headRefOid:"head\($n)",baseRefName,baseRefOid,stackEntry:null,
        mergeable:"MERGEABLE",mergeStateStatus:(if $n==501 then "UNSTABLE" else "CLEAN" end),isDraft:false,updatedAt,additions,deletions,changedFiles
      }],pageInfo:{hasNextPage:false,endCursor:null}}}}}' <<<"$pr"
      exit
    fi
    if [[ -f $HOME/long-stack ]]; then
      [[ $* == *'stackEntry { position stack { number size baseRefName } }'* ]] || exit 98
      jq '{data:{viewer:{id:"user-1"},repository:{id:"repo-1",nameWithOwner:"example/project",pullRequests:{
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
    jq '{data:{viewer:{id:"user-1"},repository:{id:"repo-1",nameWithOwner:"example/project",pullRequests:{nodes:[. | .number=99 | .url="https://github.com/example/project/pull/99" | .headRefName="feature" | .title="Review search results" | .isDraft=true | .changedFiles=103],pageInfo:{hasNextPage:false,endCursor:null}}}}}' <<<"$pr"
    echo list >>"$HOME/lists"; exit ;;
  'api --hostname github.com repos/example/project/pulls/42'"$version"|'api --hostname github.com repos/example/project/pulls/57'"$version"|\
  'api --hostname github.com repos/example/project/pulls/99'"$version"|'api --hostname github.com repos/example/project/pulls/68'"$version"|'api --hostname github.com repos/example/project/pulls/71'"$version")
    number=${4##*/} ;;
esac
if [[ -n ${number:-} ]]; then
  case $number in
    42)
      if [[ $* != *timelineItems* ]]; then echo view >>"$HOME/views"; fi
      position=1
      pr=$(jq --rawfile md "$HOME/description.md" '.body=$md | .comments=14 | .review_comments=2' <<<"$pr") ;;
    99)
      if [[ $4 != graphql ]]; then echo detail >>"$HOME/large-reads"; fi
      pr=$(jq '.number=99 | .headRefName="feature" | .title="Review search results" | .isDraft=true | .changedFiles=103 | .additions=103 | .deletions=103' <<<"$pr") ;;
    57)
      pr=$(jq '.number=57 | .title="Show recent searches in the command menu" | .isDraft=true | .headRefName="feat/history" | .additions=76 | .deletions=14 | .changedFiles=5' <<<"$pr")
      echo link >>"$HOME/links" ;;
    68)
      pr=$(jq '.number=68 | .title="Parse quoted search terms" | .headRefName="search/quotes" | .baseRefName="fix/empty-query" | .baseRefOid="1234567" | .headRefOid="2345678" | .body=null | .additions=48 | .deletions=6 | .changedFiles=2' <<<"$pr")
      position=2 ;;
    71)
      pr=$(jq '.number=71 | .title="Suggest completions for phrases" | .headRefName="search/suggestions" | .baseRefName="search/quotes" | .baseRefOid="2345678" | .headRefOid="3456789" | .isDraft=true | .additions=62 | .deletions=11 | .changedFiles=4' <<<"$pr")
      position=3 ;;
  esac
  pr=$(jq '.url="https://github.com/example/project/pull/\(.number)"' <<<"$pr")
  if [[ $4 == graphql ]]; then
    if [[ $* == *viewerMergeHeadlineText* ]]; then
      [[ $* == *viewerMergeBodyText* && $* == *"mergeType: MERGE"* && $* == *"mergeType: SQUASH"* ]] || exit 98
      jq '{data:{repository:{pullRequest:{
        number,url,headRefOid,baseRefOid,id:"pr-id",
        mergeTitle:"Merge pull request #\(.number) from example/\(.headRefName)", mergeBody:.title,
        squashTitle:"\(.title) (#\(.number))", squashBody:"Trim the query before starting a search."
      }}}}' <<<"$pr"
      exit
    fi
    if [[ $* == *timelineItems* ]]; then
      [[ $* == *"ISSUE_COMMENT, PULL_REQUEST_REVIEW"* && $* == *submittedAt* ]] || exit 98
      before=false
      if [[ $number == 42 && $* == *' -f before=older' ]]; then
        posts=$(jq -nc '[range(1;13) | {__typename:"IssueComment", id:"old\(.)",author:{login:"riley"},
          createdAt:"2026-09-20T12:00:00Z", body:"Earlier comment \(.)"}]')
        echo page >>"$HOME/older"
      elif [[ $number == 42 ]]; then
        before=true
        posts='[
          {"__typename":"IssueComment","id":"c1","author":{"login":"maya"},"createdAt":"2026-09-22T09:00:00Z","body":"Ready for a second look. Added tests for tabs and blank lines."},
          {"__typename":"PullRequestReview","id":"r1","author":{"login":"alex"},"submittedAt":"2026-09-22T10:00:00Z","state":"APPROVED","body":"The new **whitespace** cases look good."},
          {"__typename":"IssueComment","id":"c2","author":{"login":"sam"},"createdAt":"2026-09-22T11:00:00Z","body":"Also try #42.\n\n```js\nparse(\"# comment\");\n```"}
        ]'
      elif [[ $number == 99 ]]; then
        posts=$(jq -nc '[range(1;31) | {__typename:"PullRequestReview", id:"review\(.)",author:{login:"alex"},
          submittedAt:"2026-09-23T12:00:00Z",state:"COMMENTED",body:"Review \(.) of the search results."}]')
      else
        posts='[]'
      fi
      jq --argjson before "$before" --argjson posts "$posts" '{data:{repository:{pullRequest:{
        number,url,headRefOid,baseRefOid,id:"pr-id",
        timelineItems:{nodes:$posts,pageInfo:{hasPreviousPage:$before,startCursor:"older"}}
      }}}}' <<<"$pr"
      exit
    fi
    if [[ $number == 99 && $* == *reviewDecision* ]]; then
      pr=$(jq '.statusCheckRollup = [range(1;101) | {id:"c\(.)", name:"Test \(.)",conclusion:"SUCCESS"}]' <<<"$pr")
    fi
    jq '{data:{repository:{pullRequest:{
      number,url,headRefOid,baseRefOid,id:"pr-id",reviewDecision,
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
  jq '{number,html_url:.url,title,body,comments,review_comments,created_at:"2026-09-18T12:00:00Z",user:.author,draft:.isDraft,merged,state:(if .merged then "closed" else "open" end),mergeable:true,mergeable_state:"clean",head:{repo:{full_name:.headRepository.nameWithOwner},ref:.headRefName,sha:.headRefOid},base:{ref:.baseRefName,sha:.baseRefOid},changed_files:.changedFiles,additions,deletions,updated_at:.updatedAt,stack}' <<<"$pr"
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
        elif .filename == "tests/search/ranking.test.ts" then
          .patch = (["@@ -1,80 +1,80 @@", (range(1;80) | " expect(search.evaluate(fixtures.results.at(\(.)), options)).toMatchObject({position: \(.), status: expected});"),
                    "-return old;","+return ranking;"] | join("\n"))
        else . end)' ;;
  'api --hostname github.com repos/example/project/pulls/99/comments?per_page=100&sort=created&direction=desc'|\
  'api --hostname github.com repos/example/project/pulls/68/comments?per_page=100&sort=created&direction=desc') echo '[]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments?per_page=100&sort=created&direction=desc')
    echo '[{"id":12,"in_reply_to_id":11,"user":{"login":"maya"},"created_at":"2026-09-23","body":"Yes, the early return covers both cases now.","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"},{"id":11,"user":{"login":"alex"},"created_at":"2026-09-23","body":"Can we skip tokenization for whitespace too?","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/files?per_page=100&page=1')
    echo '[{"filename":"src/parser.js","status":"modified","additions":5,"deletions":2,"patch":"@@ -1,6 +1,9 @@\n export function parse(input) {\n-  const tokens = tokenize(input);\n-  return tokens;\n+  const query = input.trim();\n+  if (!query) {\n+    return [];\n+  }\n+  return tokenize(query);\n }\n \n // Search helpers"},{"filename":"src/search/index.js","status":"modified","additions":6,"deletions":6,"patch":"@@ -1 +1 @@\n-parse(raw);\n+parse(input);\n@@ -21 +21 @@\n-search(raw);\n+search(input);"},{"filename":"tests/parser.test.js","status":"added","additions":21,"deletions":0,"patch":"@@ -0,0 +1 @@\n+testEmptyQuery();"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments --method POST -f body=reviewnotehjklx -f commit_id=1234567 -f path=src/parser.js -f side=RIGHT -F line=5')
    echo '{"id":12}'; echo post >>"$HOME/posts" ;;
  *) echo "$*" >>"$TMPDIR/unexpected-helper"; exit 97 ;;
esac
