#!/usr/bin/env bash
set -euo pipefail

fail() { printf 'Cannot install pre-push guard: %s\n' "$1" >&2; exit 1; }

mode=${1:-auto}
case $mode in
  auto|--nix|--in-shell) ;;
  *) fail "unknown mode: $mode" ;;
esac

if git config --get core.hooksPath >/dev/null; then
  fail 'core.hooksPath is configured.'
else
  [[ $? == 1 ]] || fail 'cannot read core.hooksPath.'
fi

root=$(git rev-parse --show-toplevel)
hooks=$(git rev-parse --path-format=absolute --git-common-dir)/hooks
[[ ! -L $hooks ]] || fail "$hooks is a symlink."
cd "$root"

# A complete shared install needs neither Nix nor writes. Never silently
# upgrade trusted snapshots just because another worktree was created.
config=$hooks/herdr-pre-push.yml
hook=$hooks/pre-push
pin=$hooks/herdr-lefthook
for file in "$hook" "$config"; do
  [[ ! -L $file ]] || fail "$file is a symlink."
  [[ ! -e $file || -f $file ]] || fail "inspect existing $file."
done
check_config() {
  if [[ -L $config ]] || ! cmp -s lefthook.yml "$config"; then
    fail "inspect existing $config."
  fi
}
if [[ -f $config ]]; then check_config; fi
if [[ -f $hook ]]; then
  if cmp -s scripts/repo-hooks/fixtures/pre-push-v1 "$hook"; then
    [[ -x $hook && -f $config ]] || fail "incomplete install in $hooks."
    printf 'Keeping existing guard; push from the dev shell or reinstall (see DEVELOPMENT.md).\n'
    exit 0
  fi
  cmp -s scripts/repo-hooks/pre-push "$hook" || fail "inspect existing $hook."
  [[ -x $hook && -f $config ]] || fail "incomplete install in $hooks."
  runner=$(readlink "$pin") || runner=
  [[ $runner == /* && -f $runner && -x $runner ]] ||
    fail "inspect $pin; restore the dev shell or reinstall (see DEVELOPMENT.md)."
  exit 0
fi
[[ ! -e $pin && ! -L $pin ]] || fail "inspect existing $pin."

# Worktrunk's concurrent direnv allow does not put dev tools on our PATH.
# Enter the reviewed flake only for first install, rechecking paths inside.
if [[ $mode == --nix ]] || { [[ $mode == auto ]] && ! type -P lefthook >/dev/null; }; then
  command -v nix >/dev/null || fail 'need Nix or a trusted dev shell with Lefthook.'
  exec nix develop --no-update-lock-file -c bash scripts/repo-hooks/setup.sh --in-shell
fi
runner=$(type -P lefthook) || fail 'Lefthook missing from dev shell.'
runner=$(realpath "$runner")
[[ -f $runner && -x $runner && $runner != "$root/"* ]] || fail "unsafe Lefthook path: $runner."

# Publish complete files with no-clobber links, launcher last.
mkdir -p "$hooks"
tmp=$(mktemp -d "$hooks/.herdr.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
cp scripts/repo-hooks/pre-push "$tmp/hook"
chmod +x "$tmp/hook"
if [[ ! -e $config ]]; then
  cp lefthook.yml "$tmp/config"
  ln "$tmp/config" "$config"
else
  check_config
fi
ln -s "$runner" "$pin"
ln "$tmp/hook" "$hook"
printf 'Installed pre-push guard in %s (shared across worktrees).\n' "$hooks"
