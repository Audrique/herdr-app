# Herdr

Herdr is a desktop app for terminals and coding agents. Keep work in spaces, see which agents need you, and leave terminals running when you close the window.

**Audrique fork:** See [saved Spaces, sessions and Whistle](docs/desktop.md) and
[run a disposable candidate](DEVELOPMENT.md#run-the-candidate). The installers
below are for upstream Herdr, not this fork.

## Install

### Linux and macOS

```sh
curl -fsSL https://releases.herdr.dev/app/install.sh | sh
```

Linux needs a desktop session and a working Vulkan driver. macOS builds are available for Apple Silicon; Intel Mac users can [build from source](#build-from-source). Linux builds are x86-64 and ARM64.

The installer adds Herdr to your apps and puts the command in `~/.local/bin`.
Add that folder to your PATH if the installer asks.
On macOS the app lives in `~/Applications/Herdr.app`.
For drag-and-drop installation on Apple Silicon, download [Herdr.dmg](https://releases.herdr.dev/app/Herdr.dmg) and drag Herdr to Applications.

On macOS (Apple Silicon), you can also install with [Homebrew](https://brew.sh/):

```sh
brew install --cask herdr-app
```

### Windows

Run in PowerShell on x64 Windows with curl and tar installed (Windows 10 1803 or newer):

```powershell
irm https://releases.herdr.dev/app/install.ps1 | iex
```

Herdr appears in the Start menu. The installer adds `%LOCALAPPDATA%\Programs\herdr-app` to your user PATH. Open a new terminal to pick it up.

The shell and PowerShell installers download and run code. Read the [shell installer](distribution/install.sh) or [PowerShell installer](distribution/install.ps1) first if you prefer.
They also install [herdr-core](https://github.com/herdrdev/herdr-core) if it is missing.
If Core is missing, choose an existing binary or explicitly request installation.

On Windows, uninstall Herdr from **Settings → Apps → Installed apps**.
Your settings, mods, and herdr-core are kept (to remove herdr-core too, close your terminals and delete `%LOCALAPPDATA%\Programs\herdr-core`).

## Find your work

A **space** holds work on one machine, usually in one repo. Each space has **tabs**. Split a tab into **panes** to put terminals or mod panels beside each other.

An unnamed space follows its first terminal's folder. Name a space or tab when you want a label that stays.
New tabs start in the focused terminal's folder.

The agents sidebar brings agents from your spaces into one list, including workers started by another agent.
Agents that report status show as:

- **Working:** still busy.
- **Blocked:** waiting for you.
- **Done:** finished while you were looking elsewhere.
- **Idle:** not working, or a finished agent you have looked at.

Click an agent to see it. A worker without a pane opens in **peek**, over your tab. Keep it as a tab if you want it beside your other work.
Ctrl-click a live terminal address in terminal text to peek at it; use Cmd-click on macOS.
An address such as `t7` means a terminal on the same machine as the terminal showing it. `vps/t7` names one on another machine.

The window arranges terminals. The core runs them.
Closing the window leaves them running; closing a pane or tab ends its terminals.
After a reboot or core crash, kept panes come back in their last folders.
A program that tells the terminal how to resume it ([OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume), pi does) starts again there; other panes get a fresh shell.

## Work on another machine

Add an SSH machine from Settings → Machines or the sidebar's Add machine action.
Pick a host from your SSH config or type how SSH reaches it.
Spaces on that machine run their terminals there, not on your computer.

Each machine keeps its spaces, tabs and splits in its core. Connected screens share that structure and the live terminals, but keep their own focus and zoom.
Remote work keeps running when your local window closes or your laptop sleeps, as long as the remote machine and core stay up.

## Workspace and keys

The fork ships one dark workspace. Open **Settings** for Alerts and machine
connections. On Linux, press **Ctrl+Space** to enter Whistle. In Settings,
press **l** to move from the sidebar into the controls and **h** to return.
Press `:` in Whistle for the tab and space picker. Terminal find uses
**Ctrl+Shift+F** on Linux and Windows or **Cmd+F** on macOS.

The shipped global key map is empty. The Whistle mode switch, navigation,
clipboard and terminal editing bindings still work. **Ctrl+Shift+T** no longer
opens a tab. Existing personal bindings are preserved. See the
[key file guide](defaults/AGENTS.md#keys-keysjson).

Set terminal preferences in `settings.json` in the
[app home](docs/security.md#what-stays-on-disk). Merge the fields you need
into your existing file. This example uses a locally installed terminal font at 15 px.

```json
{
  "font": "JetBrains Mono",
  "font_size": 15,
  "terminal_line_height": 1.0,
  "terminal_cell_width": 1.0,
  "terminal_scroll_speed": 1.0
}
```

[TypeScript is the default](DEVELOPMENT.md#typescript-frontend) for this fork's frontend.
Herdr installs compiled JavaScript. Personal mods and hot reload still use `.js` files.

In Whistle, **?** shows [shortcuts for the current view](docs/desktop.md#finding-shortcuts).
Press **Shift+U p** then **Enter** to [review pull requests](docs/desktop.md#pull-requests).
From an expanded Space header, press **v G x** to
[review and close several sessions](docs/desktop.md#close-several-sessions).

Press **Shift+U t** and choose a task’s **Artifacts** to read its
Briefs. **Shift+U r** opens the archive for all scheduled tasks. Before the
first run, set up a [private local checkout](docs/desktop.md#scheduled-briefs).
Herdr leaves new reports untracked. You decide what to commit and push.

On macOS, Cmd+A selects the terminal's whole screen and scrollback, ready for Cmd+C.
In vim and other alternate-screen apps, it selects only that screen.
Linux and Windows keep Ctrl+A for the shell. You can bind `terminal.select_all` in `keys.json`.

[Layouts and mods](docs/mods.md) · [Commands](docs/commands.md)

### Browser

Open **Browser** in a local space with **Shift+U b**. On Linux, type
`example.com` in the address field and press **Enter** to open a regular
tab in your configured browser with your existing profile. **Change**
pins a specific browser or profile. Turn on **Open Herdr links here** to
send web links to it, even with the panel closed.

**WebKit panel** on Linux X11 and **Open persistent browser** on macOS 14+
or Windows keep a separate profile inside Herdr. Linux also
offers disposable Chrome previews. See [setup, shortcuts and profile
controls](docs/browser.md).

## Network access

This fork has no usage reporting, feedback uploads or in-app update checks.
You manage upgrades through your build or package manager. Work you request,
such as SSH connections, browser navigation and enabled GitHub automations,
can still use the network. Read [security and privacy](docs/security.md)
before installing mods or enabling integrations.

## For agents

```sh
herdr-app --skill
```

This prints the agent guide for driving the window. The herdr-core skill points agents here.
Use herdr-core for running and coordinating programs; use the app to change what you see.

```sh
herdr-app ls
herdr-app status
herdr-app commands
```

The first two inspect the open window. The command list also works without one.
See the [command reference](docs/commands.md) for arguments.

## Build from source

For bugs, mod API requests and code contributions, see [Contributing](CONTRIBUTING.md).

Use Rust 1.95.0, Zig 0.16.0, [Bun](https://bun.sh) 1.4.4 and [just](https://github.com/casey/just).
On Linux, use the [pinned Nix shell](DEVELOPMENT.md#first-checkout) or install the development packages listed in [CI](.github/workflows/ci.yml).

```sh
git clone https://github.com/Audrique/herdr-app.git
cd herdr-app
just setup
just typecheck
just build
just test
```

`just setup` fetches the pinned Ghostty submodule and installs the locked TypeScript tools.
For the full Linux checks run `nix develop -c just check`. To [test a private window](DEVELOPMENT.md#run-the-candidate)
with a separate Core, run `nix develop .#ui -c just smoke`.
Cargo compiles the frontend during debug and release builds. Use `just build-frontend` for the frontend alone.

To install the app, `just install` builds a release and adds it to your desktop.
On Linux it links to this checkout, so keep the checkout in place.
Quit and reopen Herdr to use the new build.

`just docs-check` checks generated pages and CLI examples. `just docs-generate` refreshes the reference pages.

To compare drawing changes on Windows, Linux or macOS, run the same fixed workloads against each build:

```sh
python scripts/benchmarks/bench.py --bin <app executable> --set spinners --seconds 20
```

The runner requires `hc` on PATH and uses the Python executable running the script. It prints a unique artifact folder with the run settings, counters and results, then stops its private app, terminals and core. Every set uses Python fixture programs; the default set’s TUI workload replaces historical `btop` measurements. `--only spinners` measures just the quiet native spinner scenario. `--set titles` runs eight agents whose titles spin after a prefix (`π ⠹ task`) on the main layout. Keep the window visible and the display awake, and compare the same window activity and display settings; inactive windows may draw at a lower rate. Windows records visibility, foreground activity and display Hz at each measurement boundary; other platforms mark these observations unavailable. Visibility does not establish occlusion. Draws are window render calls. Render-to-paint elapsed time stops before scene finalization, backend drawing, uploads and presentation; it is separate from OS process CPU time. Neither measures physical presentation or the FPS HUD’s derived MAX FPS.

`python scripts/benchmarks/compare.py ghostty --root <artifact folder>` reuses a run’s fake agent for the macOS comparison. Benchmark checks: `python -m unittest discover -s scripts/benchmarks -p test_bench.py`.
