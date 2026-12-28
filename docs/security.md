# Security and privacy

## Mods have your access

A mod is trusted JavaScript running inside Herdr. It can run programs with your environment, fetch URLs and read files.
The built-in file API limits writes to the app home, but a mod can run a program to write elsewhere. That is not a security boundary.
Mods can also run programs on connected machines.

There is no permission prompt for each program or network request. Read a mod before installing it, and treat it like a shell script you would run yourself.
Layouts can load mods. Check those references too.

A saved Space's optional [`beforeSession` script](desktop.md#run-commands-before-a-session)
is also trusted code. Review `spaces.json` and the selected checkout. A command
such as `direnv allow` grants trust to code from the checkout, not just to the
text in the Space settings. No such approval ships as a default. Avoid secrets
in command text, process arguments and diagnostic output.

## What stays on disk

The default app home is `~/.config/herdr-app`, including on macOS and Windows (under your user home).
`XDG_CONFIG_HOME` changes the config root. `HERDR_APP_HOME` selects an app home directly and takes precedence.

This folder holds your settings, keys, layouts, mods, generated agent guide and API types.
It also holds mod data, shared state, window positions and this screen's focus and zoom.
Older installations can still have local update notes and telemetry files. Desktop ignores them.
Mods may store sensitive data here. Herdr does not encrypt this folder.
The [installed guide's file map](../defaults/AGENTS.md#the-files) explains the files.

Scheduled Tasks and Automations store commands, prompts, folders, trigger
state and recent run metadata in plain text in `data/automations/rules.json`.
Treat this file and the working folder as trusted code. Saving an enabled
rule authorizes unattended launches with your permissions and agent settings.
Prompts are process arguments and may be visible to other Core clients.
The result view reads terminal output from Core on demand. Removing the
rule leaves Core and any agent-managed history intact.

Scheduled tasks and **Run now** also write [Briefs](desktop.md#scheduled-briefs)
in your local `agent-artifacts` Git checkout. Keep it private. Task names and
the agent's marked answer appear in plain text. Review reports for sensitive
details. The instructions to avoid secrets cannot guarantee redaction.
Removing a rule or app home does not remove reports. The viewer reads local
files as text and loads no remote content. Herdr runs no Git synchronization.
Your chosen agent can still use its configured services. It can read the prior
Brief for this task via `HERDR_PREVIOUS_BRIEF`. Treat that file and every
source it cites as untrusted input.

Enabled PR rules use your local `gh` account to poll the saved GitHub.com
repository and branch. Only the canonical PR URL is added to the prompt.
A branch match does not establish who opened the PR. Treat the PR, its
comments and the checkout as untrusted input to the agent. Review the
agent's permissions and avoid secrets in instructions.

The PR utility stores tracked PR numbers and draft text in `data/prs/`,
including after the session closes. Opening the utility queries GitHub.com
via the local `gh` account. The visible list refreshes on reports, when work
finishes and every 30 seconds. Branch matches can link PRs opened by other
people. These reads never send local drafts. A linked session name can
appear on a PR in another local session for the same repository.
Treat descriptions, reviews, links and comments as untrusted. Herdr
disables raw HTML and renders Markdown images as alternative text
without fetching them. Inspect links before following them.
Creating a GitHub stack or merging requires a separate confirmation and
uses the same local `gh` account. Check every PR listed. GitHub also merges
all open lower layers of a native stack. Herdr checks each revision before
submitting and pins the target head SHA for merges. GitHub can continue a
submitted request after you close the utility.
Posting passes one comment or a complete review to `gh`. Agent handoff sends
the PR URL, revision and your local notes to a new agent or to the named
agent in this tab. The latter uses `hc send --if idle` and submits the
prompt to that agent. Check the recipient and folder before confirming.
These operations use process arguments, so avoid secrets. Optional PR report
labels contain URLs visible to other clients of the same Core.

Spaces, tabs and splits are stored in each machine's core document, not in the app home.
Terminals and their output belong to [herdr-core](https://github.com/herdrdev/herdr-core).
Removing the app home does not stop the core or erase its data.

The app exposes a local control socket in its home so agents can inspect and drive the window.
Treat access to that home as access to the window and its commands.
Remote connections use SSH through the core.

## Browser profiles on Linux X11

The [Browser panel](browser.md#profiles-and-links) uses your configured
browser, including its extensions and signed-in accounts. The panel
is part of your ordinary browser session. For isolated storage choose
**Separate Herdr profile** or WebKit. Protect the separate profile under
`data/browser/` in the app home as you would your ordinary profile.

Herdr reads Chromium profile names and directory IDs locally. It stores
the profile choice and link preference in `shared.json`. Turning on
**Open links in Herdr** sends web links from terminals and views to this
profile. Opening the utility starts the browser directly. The browser
owns the page, address bar and form input. If you enter an address in
Herdr while the browser is closed, that input stays visible until submitted.
Desktop screenshots and other X11 clients can still see the browser.

For a new Chromium tab Herdr matches a unique window name. Firefox
and launches with a destination use a one-use page on the local loopback
interface. Herdr checks that the new window belongs to the current user
and is inside the panel before the page redirects to your destination.
The start page has a random path and disables caching and referrers.
The destination isn't a process argument. No debugging connection,
extension or screen capture is required. The retired `browser_use_chrome`
setting has no effect. If you enabled remote debugging for the previous
preview, this feature no longer needs it.

## Persistent browser

The [built-in web views](browser.md#setup) use sandboxed WebKit or WebView2 with a
dedicated profile for each app home. Its cookies, cache and website storage are
sensitive. A persistent cookie can keep a site signed in until it expires,
the site revokes it or you clear data. Sites decide how to use their storage.
Herdr provides no password manager, cookie importer, DOM inspection,
debugging port or page input commands. Type only after the native browser
has opened and check the address before signing in. HTTP is unencrypted.

The page and toolbar use native input. Herdr receives focus and lifecycle
events. A Herdr window snapshot excludes their pixels. The desktop, OS
screenshots, accessibility software and other X11 clients can still see
content or input. On Windows, the native helper starts with a restricted
environment, checks the WebView2 profile location and verifies that
password saving and form autofill are disabled. OS or enterprise browser
policies can affect the runtime. Protect the Windows account and use a
trusted installation. Trusted mods can run arbitrary programs as you. Keep
untrusted code away from the session and profile. Clipboard contents you
copy yourself can also be available to other programs.

This mode makes ordinary web requests, including to local network services.
Use a separate profile for untrusted development sites. Opening externally
passes the current full URL to another application, including query strings
and fragments. It can appear in process arguments or browser history.
Use that button only for addresses you're willing to share with that app.

## Network access and upgrades

Desktop has no telemetry collection, feedback upload or in-app updater.
Old settings such as `"telemetry": true` and `"updates": "auto"` have no
effect. There is no reporting endpoint to configure or opt out of.

Install new versions through your package manager or from source. When
Core is missing, choosing **Install it for me** downloads it. You can
also supply your own local binary.

The terminal, personal mods and enabled integrations still have network
access. In particular, configured SSH connections, browser sessions and
GitHub rules may exchange data with the destinations you choose. Review
those settings when reusing an existing app home.
