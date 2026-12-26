# Contributing

Herdr is built to be changed by your agent. If what you want can be done with a mod or a layout, build it, there is no need to wait for us.

Issues that ask for a custom mod, or for a feature a mod can already do, get closed.

The same goes for pull requests: the layouts and mods Herdr ships take fixes only. Build the features you want as your own mod.

Please open an issue for:
- bugs in Herdr itself or in the layouts and mods it ships with;
- things a mod cannot do yet (a missing API, an event, a setting).

Show what you built in [Discord](https://discord.gg/PsgRfzmUDg) or share it as a layout ([GitHub topic `herdr-layout`](https://github.com/topics/herdr-layout), see [herdr.dev/layouts](https://herdr.dev/layouts)).

## Code contributions

For the fork's Linux development environment, see [DEVELOPMENT.md](DEVELOPMENT.md).
[TypeScript is the default](DEVELOPMENT.md#typescript-frontend) for shipped views and helpers. Run `just setup` before the first build and `just typecheck` when changing frontend code.

Discuss bigger changes in an issue first. Keep PRs small and focused.

See [build from source](README.md#build-from-source) for setup. Run `just build` and `just check` (or `cargo test --locked`). On Linux, test UI changes with `scripts/desktop/sandbox up`, `scripts/desktop/sandbox shot` and `scripts/desktop/sandbox down`; it uses its own app home, core and display. Don't test against someone else's running app or core.

Keep OS-specific code only where the OS really differs. Keep small quirks near their use; put larger differences behind one small module per concern. Test Windows and macOS changes on those systems.

Desktop installs [the Herdr declarations](api/herdr.d.ts) directly. Update them alongside the native exports. Run `just api-update` after changing generated GPUI types. CI checks both against [the release contract](api/released/). Advancing that contract with `just api-bless` requires explicit maintainer approval.

When dependencies or bundled assets change, update their licenses and run `just notices`. See [licenses](licenses/README.md).
