set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

default:
    @just --list

# Prepare this checkout without installing the app or granting trust.
setup:
    git submodule update --init --depth 1 -- vendor/ghostty
    bun install --frozen-lockfile

# Check all shipped views against the pinned GPUI and Herdr declarations.
typecheck:
    bun run typecheck

# Compile the QuickJS views and Node helpers without the native build.
build-frontend:
    bun run build:frontend

# Opt in after reviewing the shared pre-push hook.
[unix]
install-hooks:
    bash scripts/repo-hooks/setup.sh

# Exercise real pushes against a temporary local bare repository only.
[unix]
test-hooks:
    bash scripts/repo-hooks/test.sh

notes-clip scene version="":
    bun scripts/notes-media.ts clip "{{scene}}" "{{version}}"

notes-upload version:
    bun scripts/notes-media.ts upload "{{version}}"

notes-check version:
    bun scripts/notes-media.ts check "{{version}}"

# Format changed Rust and JS/TS files (set FORMAT_BASE to include commits).
[linux]
format:
    bash scripts/format --write

[linux]
format-check:
    bash scripts/format --check

[linux]
lint-js:
    biome lint --reporter=summary defaults scripts tests

[linux]
lint: lint-js
    # The inherited permission-denied fixture uses from_mode(0).
    cargo clippy --locked --workspace --all-targets --no-deps -- -W clippy::non_octal_unix_permissions

[linux]
check: format-check lint test-hooks test docs-check

[macos]
[windows]
check: test

notices:
    bun scripts/notices.ts

# Before a release: tests, docs, the next version's notes and clips, then what
# changed since the last release, to review by hand.
[unix]
pre-release: test docs-check
    #!/usr/bin/env bash
    set -euo pipefail
    if ! cmp -s api/gpui-kit.d.ts api/released/gpui-kit.d.ts || ! cmp -s api/herdr.d.ts api/released/herdr.d.ts; then
      echo "error: api/released/ is behind api/: run \`just api-bless\` before tagging so shipped API additions become part of the compatibility floor." >&2
      exit 1
    fi
    if ! git diff --quiet HEAD -- api/; then
      echo "error: api/ has uncommitted changes: commit the updated api/released/ floor before tagging." >&2
      exit 1
    fi
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    last=$(git describe --tags --abbrev=0 --match 'v*')
    if grep -q "^## \[$version\]" CHANGELOG.md; then
      bun scripts/notes-media.ts check "$version"
    else
      echo "note: CHANGELOG.md has no [$version] entry yet: write the release notes before tagging."
    fi
    echo; echo "Since $last:"; git log --oneline "$last"..HEAD
    echo
    if git diff --quiet "$last"..HEAD -- src/SKILL.md; then
      echo "review: the agent manual (herdr-app --skill, src/SKILL.md) is unchanged since $last. Does it still match the changes above?"
    else
      echo "review: the agent manual (herdr-app --skill) changed since $last. Read it once more."
    fi
    echo "review: the mod guide (defaults/AGENTS.md), README.md and docs/ describe the changes above."

build:
    cargo build --locked

# Open a disposable desktop window and Core, never your installed instance.
[linux]
dev: build
    scripts/dev

# Exercise a real window on a private headless display (requires external hc).
[linux]
smoke: build
    scripts/smoke

# Rebuild and run isolated Desktop regressions (e.g. just test-ui --first-session).
[linux]
[positional-arguments]
test-ui *args: build
    scripts/test-desktop-ui "$@"

# Vendored gpui-base unit tests (Linux only; CI runs this on Linux alongside herdr-shell).
[linux]
test-base *args:
    bash scripts/test-base {{args}}

[linux]
test:
    bun install --frozen-lockfile
    bun run typecheck
    bun run test:scripts
    cargo test --locked -p herdr-app -p herdr-shell -- --test-threads 4
    bash scripts/test-base -- --test-threads 4

[macos]
[windows]
test:
    bun install --frozen-lockfile
    bun run typecheck
    bun run test:scripts
    cargo test --locked -p herdr-app -p herdr-shell

docs-generate: build
    bun scripts/docs.ts generate

api-update:
    cargo test --locked -p herdr-app --test api_lock update_api_baseline -- --ignored --nocapture

api-bless:
    cargo test --locked -p herdr-app --test api_lock bless_api_baseline -- --ignored --nocapture

docs-check: build
    bun test scripts/docs.test.ts
    bun scripts/docs.ts check

[linux]
install:
    bash scripts/install-linux

[macos]
install:
    bash scripts/install-macos

[windows]
install:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/install-windows.ps1
