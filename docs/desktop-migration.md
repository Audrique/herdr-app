# Desktop migration map

The reference is the Linux package at `5fd4dfe032e4ecad0ac0c0d39f1de5a517bd3d3d`,
including both popup fixes. It used Desktop `4db83ff8` (0.1.20) and Whistle
`00ca233b` (2.0.0). This port keeps the fork's 0.1.21 base (`132873b4`).
The old package and its patches are **not build inputs**. For behavior and
configuration see [the main layout guide](desktop.md).

## Where changes live

The rows follow the former `herdr-app.nix` order. Patch names omit
`herdr-app-` and `.patch` unless otherwise noted.

| Former input | Source in this checkout |
| --- | --- |
| `defaults` | `build.rs`, `defaults/layouts/main.json`, `src/workspace/install/mod.rs` and `src/keys/mod.rs` own managed add-on records and layout-scoped shortcuts. |
| `pane-outline`, `field-outline` | `crates/herdr-model/src/layout/appearance.rs`, `src/window/mod.rs`, `src/window/render/{corners,pane_size}.rs`, `defaults/shared/input/field-outline.ts`, `sheet-side` and `sheet-tabs`. The former `pane-frame.json` values are part of the layout, not a second config file. |
| `agent-navigation`, `sticky-normal` | `sheet-side/agents/list.ts`, the shell view and Desktop input path (`src/{terminal,window,mods}/`). Only the managed Linux main anchor gates terminal typing; a popup can take its own input. |
| `close-agent`, `management-shortcuts`, `boundary-navigation` | Window target resolution, terminal tree traversal, `src/commands/mod.rs`, `src/keys/mod.rs`, sidebar rows and the Whistle host calls. The staged key original is in `src/keys/shipped/`. |
| `actions`, `history` | New-menu manifest, `tests/frontend/input/whistle/modes.test.ts`, `src/window/session/history/mod.rs`, `src/window/session/history/undo.rs` and `defaults/frame/history`. Launch history is recorded when the async launch commits. |
| `herdr-mods.nix` Whistle payload + `herdr-whistle.patch`, then `whistle`, `whistle-resize`, `whistle-boundary-navigation` | [Owned add-ons and MIT provenance](../defaults/ADDONS.md). The pair retains the installed `nix-` identities and does not ship standalone keys. |
| `utilities`, `spaces` | `sheet-tabs` utility navigation alongside 0.1.21's tab overflow; `sheet-side`, `defaults/shared/projects/`, `defaults/addons/project-dialog.ts`, the four `nix-space-*` manifests, and `src/window/session/launch/project.rs`. Session startup sequences existing async terminal launches and stores the project root on the native space. |
| `whistle-actions`, `whistle-motions`, `close-targets` | Whistle mapping composition, step and field logic, hover versus keyboard targeting and window confirmation checks. |
| `dialog-keys`, `dialog-feedback` | `defaults/shared/input/dialog-keys.ts`, `defaults/shared/whistle/presentation/bar.ts`, frame and mod popups and terminal search. Retain the split Settings pages, Herd, SSH prompts and picker wraparound. |
| Post-patch file copies and generated manifests | Checked-in manifests; `build.rs` embeds each shared helper at the local import path. No Nix store basenames or patch step. |

## Boundaries and verification

- `test-herdr-pane-outline.sh` is split into private display suites under
  `scripts/desktop-ui`. The Desktop portion of `test-herdr-desktop.sh` is
  covered by the upgrade suite, keyboard/interaction tests and Rust sync tests.
  The upgrade test stages old records and personal files; it doesn't build an
  older Desktop package. `--legacy-whistle` also exercises an actual unpacked
  opt-in pair. See [running UI checks](../DEVELOPMENT.md#desktop-interaction-tests).
- The external installer and its `test-herdr-mods.sh`, CI Dash, Markdown viewer,
  Recap, their patches, plugin selection and user credentials stay outside the
  app. So do deployment, the Core wrapper/pin, personal settings, the writable
  `spaces.json` link and machine-specific launchers. No changes to Core or its
  protocol, and no new disclosure design.
- The Linux dev shell, `just build`, `just dev` and `just smoke` replace the
  package build for local iteration, not deployment. No test here establishes
  compatibility with a specific live home or remote machine.
