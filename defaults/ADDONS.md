# Desktop add-on sources

`addons/nix-whistle` and `addons/nix-whistle-ui` are maintained here, based on
[Tuuxic/herdr-whistle at 00ca233b](https://github.com/Tuuxic/herdr-whistle/tree/00ca233b8c3cfab8f580bd1ddad0cfb5888a163f).
Both retain the upstream MIT license. Keep it with reused code, including
`bar.js` and `keynav.js`, and in the [notice inventory](../licenses/inventory.json).
These are modified sources, not a submodule or a patch application step.

The `nix-` names are existing installation identities. Changing them would
strand layout references, key bindings and personal copies. The unprefixed
`whistle` and `whistle-ui` folders still belong to the user. The bundled
pair does not supply standalone `keys.json` files. [Desktop](../src/keys.rs)
adds managed shortcuts in memory. The bundled anchor reads `keys.json` for
[diagnostics](addons/nix-whistle/config.js), never to claim or rewrite keys.
Its settings edits target only `whistle.json` and must match the last read;
see the [upgrade check](../scripts/desktop-ui/upgrade.sh).

`addons/nix-browser` is a Linux-only local preview. The JS view and its
Node helper communicate through a per-preview mailbox; only the helper
owns the Chrome debugging pipes. Keep the explicit Go action, origin check,
watchdog and temporary profile. Don't test with personal pages or profiles.
See [the private loopback test](../scripts/desktop-ui/browser.sh).

`shared/` holds the single sources of project startup, worktree approvals,
field outlines and dialog input. The four `nix-space-*` manifests select
different actions on one `project-dialog.js`. The embedded copies need local
imports: a mod cannot import from a sibling directory. Edit the source here,
not the files in an installed app home.
