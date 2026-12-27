set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

default:
    @just --list

# Prepare this checkout without installing the app or granting trust.
setup:
    git submodule update --init --depth 1 -- vendor/ghostty
    bun install --frozen-lockfile

# Check views, Node helpers, Bun tools and tests without emitting JavaScript.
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
    bun scripts/notes/media.ts clip "{{scene}}" "{{version}}"

notes-upload version:
    bun scripts/notes/media.ts upload "{{version}}"

notes-check version:
    bun scripts/notes/media.ts check "{{version}}"

# Apply Rust and Biome formatting to the owned source tree.
[linux]
format:
    bash scripts/quality/format --write

[linux]
format-check:
    bash scripts/quality/format --check

[linux]
[private]
_ready:
    @test -x node_modules/.bin/oxlint && test -f vendor/ghostty/build.zig || { echo "Run just setup first to install the locked tools and Ghostty source." >&2; exit 1; }

# Check formatting, typed frontend code, dependencies and all native targets.
[linux]
lint: _ready format-check
    bun run lint
    bun scripts/frontend/dependencies.ts
    bun scripts/quality/crates/dependencies.ts
    cargo run --quiet --locked --profile test -p herdr-lint
    biome lint --error-on-warnings --reporter=summary tests/fixtures
    cargo machete --skip-target-dir ./Cargo.toml crates
    cargo clippy --locked --profile test --workspace --all-targets --no-deps -- -D warnings

# Linux CI and local verification share this path. Tests build the docs binary.
[linux]
check: lint test-hooks test _docs

[macos]
[windows]
check: test

notices:
    bun scripts/release/notices.ts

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
      bun scripts/notes/media.ts check "$version"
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
    scripts/desktop/dev

# Exercise a real window on a private headless display (requires external hc).
[linux]
smoke: build
    scripts/desktop/smoke

# Rebuild and run isolated Desktop regressions (e.g. just test-ui --first-session).
[linux]
[positional-arguments]
test-ui *args: build
    scripts/desktop-ui/test "$@"

# Test gpui-base in its own locked workspace.
[linux]
[positional-arguments]
test-base *args:
    bash scripts/ci/test-base "$@"

# Test the installed modules, native app, shell, GPUI and packaging.
[linux]
test: _ready
    bun run test:scripts
    cargo test --locked --workspace -- --test-threads 4
    bash scripts/ci/test-base -- --test-threads 4
    python3 -B -m unittest discover -s scripts/release -p test_distribution.py

[macos]
[windows]
test: typecheck
    bun run test:scripts
    cargo test --locked --workspace

docs-generate: build
    bun scripts/docs/commands.ts generate

api-update:
    cargo test --locked -p herdr-app --test api_lock update_api_baseline -- --ignored --nocapture

api-bless:
    cargo test --locked -p herdr-app --test api_lock bless_api_baseline -- --ignored --nocapture

[private]
_docs:
    bun scripts/docs/commands.ts check

docs-check: build _docs
    bun test scripts/docs/commands.test.ts

[linux]
install:
    bash scripts/install/linux

[macos]
install:
    bash scripts/install/macos

[windows]
install:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/install/windows.ps1
