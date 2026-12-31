#!/usr/bin/env python3
"""GitHub CLI double for the isolated PR confirmation suite."""
import json
from pathlib import Path
import re
import sys
import time

home = Path.home()
repo = "example/project"
uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42"
size = int((home / "stack-size").read_text())
case = (home / "case").read_text().strip()
independent = case in {"cli-close", "cli-batch"}
native_size = 0 if independent or case == "cli-create" else 2 if case == "cli-append" else size
args = sys.argv[1:]
assert args[:3] == ["api", "--hostname", "github.com"]
path = args[3]
fields = dict(arg.split("=", 1) for arg in args[4:] if "=" in arg)
query = fields.get("query", "")


def record(log, value):
    with (home / log).open("a") as out:
        print(value, file=out)


def send(body, status=None):
    if status:
        print(f"HTTP/2.0 {status} Response\nContent-Type: application/json\r\n\r")
    print(json.dumps(body))
    sys.exit(1 if status and status >= 400 else 0)


def graphql(**data):
    changed = case == "account" and (home / "changed-viewer").exists()
    send({"data": {"viewer": {"id": "user-2" if changed else "user-1"}, "repository": data}})


def gate(stage):
    if case == "keyboard" and (home / "confirmed").exists():
        (home / stage).touch()
        until = time.monotonic() + 22
        while not (home / f"release-{stage}").exists():
            if time.monotonic() > until:
                sys.exit(98)
            time.sleep(0.05)


def card(i):
    number = 200 + i
    entry = dict(position=i, stack=dict(number=20, size=native_size, baseRefName="main"))
    base = 0 if independent else i - 1
    advanced = case == "cli-batch" and (home / "advanced").exists()
    return dict(
        number=number, title=f"Search rollout, part {i}",
        url=f"https://github.com/{repo}/pull/{number}",
        author=dict(login="maya"), headRepository=dict(nameWithOwner=repo),
        state="OPEN", isDraft=False, changedFiles=2, additions=16, deletions=3,
        headRefName="review" if i == size else f"layer-{i}",
        baseRefName="main" if not base else f"layer-{base}",
        headRefOid=f"commit-{i}", baseRefOid="landed" if advanced else f"commit-{base}",
        mergeable="MERGEABLE", mergeStateStatus="CLEAN", updatedAt="2026-09-11T12:00:00Z",
        stackEntry=entry if 1 < native_size and i <= native_size else None,
    )


record("requests", f"{case} {path}")
if independent and "--method" in args:
    record("writes", f"{case} {path}")
    if case == "cli-close":
        assert "PATCH" in args and fields["state"] == "closed"
        send(dict(number=int(path.split("/")[-1]), state="closed", merged=False))
    assert "PUT" in args and fields["merge_method"] == "squash"
    if path == f"repos/{repo}/pulls/201/merge":
        assert fields["sha"] == "commit-1"
        (home / "advanced").touch()
        send(dict(merged=True, sha="landed"), 200)
    assert path == f"repos/{repo}/pulls/202/merge" and fields["sha"] == "commit-2"
    send(dict(message="Required review missing"), 422)
if case in {"cli-create", "cli-append"} and "--method" in args:
    record("writes", case)
    assert "POST" in args
    expected = [201, 202, 203] if case == "cli-create" else [203]
    assert path == f"repos/{repo}/stacks" + ("/20/add" if case == "cli-append" else "")
    assert [a for a in args if a.startswith("pull_requests")] == [f"pull_requests[]={n}" for n in expected]
    send(dict(number=20, pull_requests=[dict(number=n) for n in (201, 202, 203)]))
if case == "cli-review" and "--method" in args:
    record("writes", "comment")
    assert "POST" in args and path == f"repos/{repo}/issues/201/comments"
    assert fields["body"] == "Check empty results"
    send(dict(id=2001))
if case == "cli-review" and query.startswith("mutation("):
    record("writes", "review")
    assert "addPullRequestReview" in query and fields["head"] == "commit-1"
    assert fields["path0"] == "ranking.ts" and fields["note0"] == "Cover the fallback"
    send(dict(data=dict(addPullRequestReview=dict(pullRequestReview=dict(id="review-1", state="COMMENTED")))))
if "--method" in args:
    record("writes", case)
    assert case in {"keyboard", "rejection", "interrupted", "lost", "mismatch", "queue"}
    assert path == f"repos/{repo}/pulls/224/merge-async"
    assert "--include" in args and "PUT" in args and "sha=commit-24" in args
    if case == "queue":
        assert fields["merge_action"] == "merge_queue" and "merge_method" not in fields
        send(dict(status="enqueued"), 200)
    assert fields["merge_action"] == "direct_merge" and fields["merge_method"] == "squash"
    if case == "rejection":
        send(dict(message="Required review missing"), 422)
    if case == "lost":
        sys.exit(1)
    if case == "mismatch":
        send(dict(status="merged", details=dict(expected_head_sha="another-head")), 200)
    gate("merging")
    send(dict(status="pending", details=dict(uuid=uuid, expected_head_sha="commit-24")), 202)

if path.endswith(f"merge-async/{uuid}"):
    record("polls", case)
    if case == "interrupted" and not (home / "resolve-interrupted").exists():
        sys.exit(1)
    send(dict(status="merged", details=dict(sha="landed")))

if path == "graphql":
    if "HerdrMergeResult(" in query:
        record("observations", case)
        merged = (home / f"resolve-{case}").exists()
        values = {}
        for i in range(1, size + 1):
            pr = card(i)
            done = merged or (case == "queue" and i == 1)
            pr.update(state="MERGED" if done else "OPEN", isInMergeQueue=case == "queue" and not done)
            values[f"p{pr['number']}"] = pr
        graphql(nameWithOwner=repo, **values)
    if "HerdrReadScope(" in query:
        graphql(id="repo-1", nameWithOwner=repo)
    if "HerdrStackPreview(" in query:
        numbers = re.findall(r"p(\d+): pullRequest\(number: \1\)", query)
        assert 1 <= len(numbers) <= 25
        layers = {"p" + n: card(int(n) - 200) for n in numbers}
        graphql(id="repo-1", nameWithOwner=repo, **layers)
    if "pullRequests(states:" in query:
        record("lists", size)
        page = dict(hasNextPage=False, endCursor=None)
        graphql(id="repo-1", nameWithOwner=repo, pullRequests=dict(
            nodes=[card(i) for i in range(size, 0, -1)], pageInfo=page,
        ))
    if "mergeQueue(branch:" in query:
        assert fields["branch"] == "main" and fields["ref"] == "refs/heads/main"
        graphql(
            id="repo-1", nameWithOwner=repo, viewerDefaultMergeMethod="SQUASH",
            mergeQueue=dict(id="queue") if case == "queue" else None,
            mergeCommitAllowed=True, squashMergeAllowed=True, rebaseMergeAllowed=True,
            ref=dict(refUpdateRule=None, rules=dict(nodes=[], pageInfo=dict(hasNextPage=False))),
        )
    if "query HerdrPull(" in query:
        pr = card(int(fields["number"]) - 200)
        pr["id"] = f"pr-{pr['number']}"
        if "timelineItems(" in query:
            pr["timelineItems"] = dict(nodes=[], pageInfo=dict(hasPreviousPage=False, startCursor=None))
        if "viewerMergeHeadlineText" in query:
            pr.update(mergeTitle="Merge search", mergeBody="", squashTitle=pr["title"], squashBody="")
        checks = dict(state="SUCCESS", contexts=dict(nodes=[], totalCount=0))
        commit = dict(oid=pr["headRefOid"], statusCheckRollup=checks)
        pr.update(reviewDecision="APPROVED", commits=dict(nodes=[dict(commit=commit)]))
        graphql(pullRequest=pr)
if path == f"repos/{repo}":
    gate("checking")
    send(dict(
        id=42, full_name=repo, default_branch="main", archived=False, permissions=dict(push=True),
        allow_merge_commit=True, allow_squash_merge=True, allow_rebase_merge=True,
    ))
if re.fullmatch(r"repos/example/project/pulls/2\d\d/comments\?per_page=100&sort=created&direction=desc", path):
    send([])
if re.fullmatch(r"repos/example/project/pulls/2\d\d/files\?per_page=100&page=1", path):
    send([dict(filename=name, status="modified", additions=1, deletions=0,
               patch="@@ -1 +1,2 @@\n first\n+second")
          for name in ("search.ts", "ranking.ts")])
if match := re.fullmatch(r"repos/example/project/pulls/(2\d\d)", path):
    i = int(match[1]) - 200
    pr = card(i)
    if case == "stale" and (home / "confirm-stale").exists():
        pr["headRefOid"] = "changed"
    if i == 12 and case == "account" and (home / "confirm-account").exists():
        (home / "changed-viewer").touch()
    send(dict(
        number=pr["number"], html_url=pr["url"], title=pr["title"], body="Search results",
        user=pr["author"], draft=False, merged=False, state="open", mergeable=True,
        mergeable_state="clean", changed_files=2, additions=16, deletions=3, updated_at=pr["updatedAt"],
        head=dict(repo=dict(full_name=repo), ref=pr["headRefName"], sha=pr["headRefOid"]),
        base=dict(ref=pr["baseRefName"], sha=pr["baseRefOid"]),
        stack=dict(position=i, number=20, size=native_size, base=dict(ref="main")) if pr["stackEntry"] else None,
    ))
record("unexpected", json.dumps(args))
sys.exit(98)
