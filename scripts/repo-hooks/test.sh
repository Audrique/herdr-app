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
# Model Desktop's PATH. Only the fake Nix shell can expose real Lefthook;
# never evaluate a flake, run direnv, or depend on the caller's approvals.
mkdir "$tmp/bin" "$tmp/dev shell"
for tool in bash cat chmod cmp cp dirname env git grep ln mkdir mktemp readlink realpath rm sh; do
  ln -s "$(type -P "$tool")" "$tmp/bin/$tool"
done
runner=$(realpath "$(type -P lefthook)")
ln -s "$runner" "$tmp/dev shell/lefthook"
cat > "$tmp/bin/nix" <<'EOF'
#!/bin/sh
set -eu
echo "$*" >> "$HOME/nix.log"
[ "$*" = 'develop --no-update-lock-file -c bash scripts/repo-hooks/setup.sh --in-shell' ]
shift 3
export PATH="$HOME/dev shell:$PATH"
exec "$@"
EOF
chmod +x "$tmp/bin/nix"
export PATH="$tmp/bin"
if command -v lefthook; then exit 1; fi

setup=(bash scripts/repo-hooks/setup.sh --nix)
hook=.git/hooks/pre-push
config=.git/hooks/herdr-pre-push.yml
pin=.git/hooks/herdr-lefthook
git config core.hooksPath custom
reject core.hooksPath "${setup[@]}"
git config --unset core.hooksPath
ln -s missing "$hook"
reject 'is a symlink' "${setup[@]}"
[[ -L $hook ]]
rm "$hook"
echo existing > "$hook"
reject 'inspect existing' "${setup[@]}"
[[ $(<"$hook") == existing && ! -e $config ]]
rm "$hook"
ln -s missing "$pin"
reject 'inspect existing' "${setup[@]}"
[[ -L $pin && ! -e $config && ! -e $hook ]]
rm "$pin"
echo unrelated > "$config"
reject 'inspect existing' "${setup[@]}"
[[ $(<"$config") == unrelated && ! -e $hook ]]
rm "$config"

# Preserve the old PATH-based guard exactly; don't refresh on branch creation.
cp scripts/repo-hooks/fixtures/pre-push-v1 "$hook"
chmod +x "$hook"
reject 'incomplete install' "${setup[@]}"
cp lefthook.yml "$config"
ln "$hook" "$tmp/legacy"
"${setup[@]}"
[[ $hook -ef $tmp/legacy && ! -e $pin && ! -e $tmp/nix.log ]]
rm "$hook" "$config"

# Don't recursively enter Nix or leave a partial install if the shell is broken.
rm "$tmp/dev shell/lefthook"
reject 'Lefthook missing from dev shell' "${setup[@]}"
[[ ! -e $hook && ! -e $config && ! -L $pin ]]
rm "$tmp/nix.log"
ln -s "$runner" "$tmp/dev shell/lefthook"

# Bare invocation also bootstraps without Lefthook. A normal in-shell install
# needs no Nix; neither case may refresh the hook on a later pre-start.
bash scripts/repo-hooks/setup.sh
[[ $(readlink "$pin") == "$runner" && -s $tmp/nix.log ]]
rm "$hook" "$config" "$pin" "$tmp/nix.log"
PATH="$tmp/dev shell:$PATH" bash scripts/repo-hooks/setup.sh
[[ ! -e $tmp/nix.log ]]
rm "$hook" "$config" "$pin"
"${setup[@]}"
[[ $(readlink "$pin") == "$runner" && -s $tmp/nix.log ]]
rm "$tmp/nix.log"
ln "$hook" "$tmp/original"
"${setup[@]}"
[[ $hook -ef $tmp/original && ! -e $tmp/nix.log ]]

# A missing pin must fail closed, not evaluate a checkout or fall back to PATH.
rm "$pin"
reject 'restore the dev shell' "${setup[@]}"
reject 'Missing pinned Lefthook' git push origin HEAD:refs/heads/topic
ln -s "$tmp/collected" "$pin"
reject 'Missing pinned Lefthook' env PATH="$tmp/dev shell:$PATH" git push origin HEAD:refs/heads/topic
rm "$pin"
ln -s "$runner" "$pin"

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
cp lefthook-local.yml lefthook.yml
cat > lefthook <<'EOF'
#!/bin/sh
echo unsafe > "$HOME/unsafe"
exit 1
EOF
chmod +x lefthook
export PATH="$PWD:$PATH"
reject 'remote destination refs/heads/main is protected' git push origin :refs/heads/main
reject 'remote destination refs/heads/master is protected' git push --force origin HEAD:refs/heads/master
git push -q origin HEAD:refs/heads/linked
[[ ! -e $tmp/unsafe && ! -e $tmp/nix.log ]]
echo 'Pre-push guard tests passed.'
