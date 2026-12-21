# Layouts and mods

The fork ships one dark workspace. The main layout arranges the window and mods draw its panels.

Read the [layout and mod guide](../defaults/AGENTS.md). This is the same guide Herdr writes into your app home on every start, so people and agents work from one source of truth.
It covers layouts, settings, keys, overlays, mod code and the app API.

For live folder updates, `watchFolder(path)` returns an awaitable promise with
`cancel()`. Keep the promise and cancel it when the folder is no longer shown;
it resolves with `[]` and releases that call without stopping other mods' watches.

The fork's [bundled frontend](../DEVELOPMENT.md#typescript-frontend) uses TypeScript by default.
Personal mods still load JavaScript. Compile TypeScript to local `.js` modules before copying it into your app home.

The generated `herdr.d.ts` and `gpui-kit.d.ts` beside your installed guide describe the full API for your version.

Use [`settings.json`](../README.md#workspace-and-keys) for terminal fonts
and spacing. Settings handles alerts and machine connections.
Keep personal mods in separate folders. Herdr refreshes bundled files on
startup and preserves personal copies. Save to reload and check for errors.

```sh
herdr-app check ~/.config/herdr-app/mods/my-panel
herdr-app status
```

The check loads a mod and renders it once. It does not replace looking at the result in the window.

Mods can run programs, read files and use the network. Only install code you trust.
See [security and privacy](security.md).

[Back to Herdr](../README.md)
