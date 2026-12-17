#!/usr/bin/env bash
set -euo pipefail

fail() { printf 'Cannot install pre-push guard: %s\n' "$1" >&2; exit 1; }

if git config --get core.hooksPath >/dev/null; then
  fail 'core.hooksPath is configured.'
else
  [[ $? == 1 ]] || fail 'cannot read core.hooksPath.'
fi

root=$(git rev-parse --show-toplevel)
hooks=$(git rev-parse --path-format=absolute --git-common-dir)/hooks
[[ ! -L $hooks ]] || fail "$hooks is a symlink."
mkdir -p "$hooks"
cd "$root"

# Check both shared paths before installing either. Never replace a different
# hook or silently upgrade the trusted snapshot from another worktree.
check() {
  local src=$1 dest=$2
  [[ ! -L $dest ]] || fail "$dest is a symlink."
  if [[ -e $dest ]]; then
    if [[ ! -f $dest ]] || ! cmp -s "$src" "$dest"; then
      fail "inspect existing $dest."
    fi
  fi
}
config=$hooks/herdr-pre-push.yml
hook=$hooks/pre-push
check scripts/repo-hooks/pre-push "$hook"
check lefthook.yml "$config"
if [[ -e $hook ]]; then
  [[ -x $hook && -f $config ]] || fail "incomplete install in $hooks."
  exit 0
fi

command -v lefthook >/dev/null || fail 'run setup with Lefthook on PATH.'
# Publish complete files with no-clobber hard links, launcher last.
tmp=$(mktemp -d "$hooks/.herdr.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
if [[ ! -e $config ]]; then
  cp lefthook.yml "$tmp/config"
  ln "$tmp/config" "$config"
else
  check lefthook.yml "$config"
fi
cp scripts/repo-hooks/pre-push "$tmp/hook"
chmod +x "$tmp/hook"
ln "$tmp/hook" "$hook"
printf 'Installed pre-push guard in %s (shared across worktrees).\n' "$hooks"
