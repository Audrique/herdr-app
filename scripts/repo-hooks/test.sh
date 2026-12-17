#!/usr/bin/env bash
set -euo pipefail

src=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/herdr-hooks.XXXXXXXX")
tmp=$(cd "$tmp" && pwd)
trap 'rm -rf "$tmp"' EXIT
# Never inherit the caller's repository, signing, hooks, remotes or credentials.
for var in ${!GIT_@} ${!LEFTHOOK@}; do unset "$var"; done
export HOME="$tmp" XDG_CONFIG_HOME="$tmp" GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
unset CI
cd "$tmp"
git init -q --bare remote.git
git init -q -b topic 'trusted checkout'
cd 'trusted checkout'
git remote add origin "$tmp/remote.git"
git -c user.name=test -c user.email=test@example.org commit -qm seed --allow-empty
git worktree add -q --detach ../linked
git -c user.name=test -c user.email=test@example.org commit -qm base --allow-empty
git push -q origin HEAD:refs/heads/main HEAD:refs/heads/master
git -c user.name=test -c user.email=test@example.org commit -qm change --allow-empty
mkdir scripts
cp -R "$src/scripts/repo-hooks" scripts/
cp "$src/lefthook.yml" .

reject() {
  local message=$1
  shift
  if "$@" >"$tmp/log" 2>&1 || ! grep -Fq "$message" "$tmp/log"; then
    printf 'Expected refusal (%s): %s\n' "$message" "$*" >&2
    cat "$tmp/log" >&2
    exit 1
  fi
}
setup=(bash scripts/repo-hooks/setup.sh)
hook=.git/hooks/pre-push
git config core.hooksPath custom
reject core.hooksPath "${setup[@]}"
git config --unset core.hooksPath
ln -s missing "$hook"
reject 'is a symlink' "${setup[@]}"
[[ -L $hook ]]
rm "$hook"
echo existing > "$hook"
reject 'inspect existing' "${setup[@]}"
[[ $(<"$hook") == existing && ! -e .git/hooks/herdr-pre-push.yml ]]
rm "$hook"
"${setup[@]}"
ln "$hook" "$tmp/original"
"${setup[@]}"
[[ $hook -ef $tmp/original ]]

git branch main
git push -q origin main:refs/heads/main-next HEAD:refs/tags/master
for branch in main master; do
  ref=refs/heads/$branch
  reject "remote destination $ref is protected" git push origin "HEAD:$ref"
  reject "remote destination $ref is protected" git push origin --delete "$ref"
  reject "remote destination $ref is protected" git push origin HEAD:refs/heads/another "+topic:$ref"
  [[ $(git --git-dir=../remote.git rev-parse "$ref") == "$(git rev-parse HEAD^)" ]]
done
[[ -z $(git ls-remote origin refs/heads/another) ]]

# An older linked worktree has no tooling and must not supply hook commands.
cd ../linked
printf 'pre-push: {skip: true}\n' > lefthook-local.yml
reject 'remote destination refs/heads/main is protected' git push origin :refs/heads/main
reject 'remote destination refs/heads/master is protected' git push --force origin HEAD:refs/heads/master
git push -q origin HEAD:refs/heads/linked
echo 'Pre-push guard tests passed.'
