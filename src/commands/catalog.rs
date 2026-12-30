//! The CLI, control socket and mods share one catalog. Only the window
//! resolves pane focus and document ownership against the live model.
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Arg {
    pub name: &'static str,
    pub required: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Document {
    TargetSpace,
    NewSpace,
    ParkedTerminal,
    LayoutNode,
}

#[derive(Clone, Copy)]
enum Pane {
    Implicit,
    Direction,
    SplitPlacement,
}

#[derive(Serialize)]
pub struct Command {
    pub name: &'static str,
    pub args: &'static [Arg],
    pub about: &'static str,
    #[serde(skip)]
    pub(crate) document: Option<Document>,
    #[serde(skip)]
    pane: Option<Pane>,
}

impl Command {
    const fn writes(mut self, target: Document) -> Self {
        self.document = Some(target);
        self
    }

    const fn uses_pane(mut self, pane: Pane) -> Self {
        self.pane = Some(pane);
        self
    }

    pub(crate) fn needs_model_pane(&self, args: &Value, focused_block: bool) -> bool {
        match self.pane {
            Some(Pane::Implicit) => args.get("pane").and_then(Value::as_str).is_none(),
            // Directional navigation can start at a focused layout block.
            Some(Pane::Direction) => !focused_block,
            Some(Pane::SplitPlacement) => matches!(
                args.get("place").and_then(Value::as_str),
                Some("right" | "down")
            ),
            None => false,
        }
    }
}

const fn req(name: &'static str) -> Arg {
    Arg {
        name,
        required: true,
    }
}

const fn opt(name: &'static str) -> Arg {
    Arg {
        name,
        required: false,
    }
}

const fn cmd(name: &'static str, args: &'static [Arg], about: &'static str) -> Command {
    Command {
        name,
        args,
        about,
        document: None,
        pane: None,
    }
}

pub const COMMANDS: &[Command] = &[
    cmd(
        "prs.status",
        &[],
        "Inspect PR selection, mode, local session checkouts and supported PR commands in the running Desktop.",
    ),
    cmd(
        "prs.list",
        &[req("space"), opt("pane"), opt("repo")],
        "List open and session-linked PRs, revisions and stack membership without changing focus. Pass a pane for multiple checkouts.",
    ),
    cmd(
        "prs.inspect",
        &[req("space"), opt("pane"), req("repo"), req("number"), opt("head"), opt("base"), opt("page")],
        "Read a PR by number in owner/repo, including revision, checks, merge readiness and optionally a changed-files page. Pass head and base together.",
    ),
    cmd(
        "prs.open",
        &[req("space"), opt("pane"), req("repo"), req("number"), opt("head"), opt("base"), opt("view"), opt("path"), opt("page")],
        "Show overview (default), changes or file by path in the requested session. Repeating the same view keeps its position. No GitHub writes.",
    ),
    cmd(
        "prs.link",
        &[req("space"), opt("pane"), req("repo"), req("number"), opt("head"), opt("base")],
        "Link a GitHub PR to a local session, keeping its drafts. Pass both revision IDs to pin a comparison.",
    ),
    cmd(
        "prs.unlink",
        &[req("space"), opt("pane"), req("repo"), req("number")],
        "Hide an automatic or manual PR link locally, preserving drafts. No GitHub connection required.",
    ),
    cmd(
        "prs.drafts",
        &[req("space"), opt("pane"), req("repo"), req("number"), opt("id")],
        "Read local review notes or just one by ID, including any pinned file and line anchors. Works offline.",
    ),
    cmd(
        "prs.draft",
        &[req("space"), opt("pane"), req("repo"), req("number"), req("head"), req("base"), req("body"), opt("path"), opt("side"), opt("line"), opt("start"), opt("page"), opt("id"), opt("previous")],
        "Save a local note for a revision. Optionally select a path and RIGHT or LEFT line range. Pass id and previous body together to edit in place.",
    ),
    cmd(
        "prs.discard",
        &[req("space"), opt("pane"), req("repo"), req("number"), req("id"), req("previous")],
        "Discard a local draft only if its ID and previous body still match. No GitHub writes.",
    ),
    cmd(
        "prs.stack",
        &[req("space"), opt("pane"), req("repo"), req("number"), opt("head"), opt("base")],
        "Read ordered GitHub stack membership and a compatible session proposal for create or append, without writing.",
    ),
    cmd(
        "prs.preview",
        &[req("space"), opt("pane"), req("repo"), req("action"), opt("number"), opt("head"), opt("base"), opt("id"), opt("targets"), opt("method")],
        "Preview comment (one draft ID), review or handoff with number/head/base. Create or append with targets from prs.stack. Close or merge by number or exact targets. Merge requires method merge, squash, rebase or queue. Five-minute single-use token. No writes.",
    ),
    cmd(
        "prs.confirm",
        &[req("space"), opt("pane"), req("repo"), req("token"), req("confirm")],
        "Execute the reviewed action once. Requires the original session, checkout and token, plus explicit confirm=true.",
    ),
    cmd(
        "prs.cancel",
        &[req("space"), opt("pane"), req("repo"), req("token")],
        "Cancel a pending PR preview without making any writes.",
    ),
    cmd(
        "prs.result",
        &[req("space"), opt("pane"), req("repo"), req("token")],
        "Read an action result. Check queued or pending merges against GitHub without replaying the write.",
    ),
    // What exists.
    cmd(
        "space.new",
        &[
            opt("name"),
            opt("folder"),
            opt("project"),
            opt("tabs"),
            opt("tab"),
            opt("argv"),
            opt("task"),
            opt("machine"),
            opt("focus"),
        ],
        "Make a space: its name (default: none, so it's called after where its first terminal is), the folder its terminals start in (default: the focused terminal's), its first tab's name (default: none, so it's called by its number), optionally an agent (argv) and its first message (task), and the machine it lives on (`hc machine ls`; default the focused space's machine for keys and clicks, this computer for scripts; empty string: this computer; its terminals start in that machine's home unless folder). It is shown at once; focus false keeps the shown space and tab (with no space shown, the new space is shown). A saved local project can pass its root as project, its checkout as folder and optional tabs: [{name?, panes: [argv, ...], split?: 'right' or 'down'}]. Each argv is literal; [] starts a shell.",
    )
    .writes(Document::NewSpace),
    cmd(
        "space.close",
        &[opt("id"), opt("confirmed")],
        "Close a space and end its terminals (asks first unless confirmed).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "space.rename",
        &[opt("id"), opt("name")],
        "Rename a space (asks the person when no name; an empty name: called after where its first terminal is again).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "space.move",
        &[req("id"), req("index")],
        "Move a space to a position (1 = first).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "tab.new",
        &[
            opt("name"),
            opt("space"),
            opt("folder"),
            opt("argv"),
            opt("task"),
            opt("mod"),
            opt("props"),
            opt("focus"),
        ],
        "Make a tab in a space (default: the selected one; name default: none, so it's called by its number) with a terminal in folder (default: the focused terminal's), optionally an agent (argv) and its first message (task); or with a mod as its only pane (`mod`, its `props`: a file, a board). It is shown at once; focus false adds it last in its space and keeps the shown space and the target space's selected tab. With no space open, a person's new tab starts a space (as space.new).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "tab.close",
        &[opt("id"), opt("confirmed")],
        "Close a tab and end its terminals (interactive main layout asks first).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "tab.rename",
        &[opt("id"), opt("name")],
        "Rename a tab (asks the person when no name; an empty name: called by its number again).",
    )
    .writes(Document::TargetSpace),
    cmd(
        "tab.move",
        &[opt("id"), opt("index"), opt("by")],
        "Move a tab (the active one if no id) to a position in its space (1 = first), or `by` places left (-) or right (+), wrapping.",
    )
    .writes(Document::TargetSpace),
    cmd(
        "pane.split",
        &[
            req("direction"),
            opt("pane"),
            opt("argv"),
            opt("mod"),
            opt("props"),
        ],
        "Split a pane (default: the focused one) \"right\" or \"down\" with a new terminal, or with a mod (`mod`, its `props`) beside it.",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::Implicit),
    cmd(
        "pane.close",
        &[opt("pane"), opt("confirmed")],
        "Close a pane and end its terminal (interactive main layout asks first).",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::Implicit),
    cmd(
        "terminal.open",
        &[opt("argv"), opt("folder"), opt("place"), opt("name")],
        "Start a terminal: as a new tab (place \"tab\", default), or \"right\"/\"down\" of the focused pane.",
    )
    .uses_pane(Pane::SplitPlacement),
    cmd(
        "terminal.keep",
        &[req("terminal"), opt("place")],
        "Give a running terminal without a pane (a sub-agent) a pane: a new tab, or \"right\"/\"down\".",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::SplitPlacement),
    cmd(
        "terminal.park",
        &[req("terminal")],
        "Take a terminal's pane away and disable core keep; it keeps running (a sub-agent shows under its parent again).",
    )
    .writes(Document::ParkedTerminal),
    cmd(
        "terminal.right_click",
        &[req("to"), opt("terminal")],
        "Where right-clicks in a terminal (default: the focused one) go when its program takes the mouse: \"program\" or \"menu\" (Herdr's, the default). Shift+right-click is always the menu.",
    ),
    cmd(
        "terminal.pin",
        &[req("terminal"), req("pinned")],
        "Pin an agent to the top of the agent lists (pinned true) or unpin it (false). Pins are kept with the terminal, so every Herdr client shows them, and end with it.",
    ),
    cmd(
        "terminal.kill",
        &[req("terminal"), opt("include_placed"), opt("confirmed")],
        "End a terminal and its sub-agents. Interactive callers can pass confirmed: false to ask before ending the selected tree. Omit it for immediate termination. Set include_placed to true to also end branches whose first sub-agent has a pane or a herdr.space label. Core still applies parent-lifetime rules.",
    ),
    // What you see.
    cmd(
        "browser.open",
        &[],
        "Start or focus the browser inside the visible local Browser utility (Linux X11, macOS 14+ or Windows). For interactive use only.",
    ),
    cmd(
        "space.select",
        &[opt("index"), opt("id")],
        "Show a space (by position or id).",
    ),
    cmd("space.next", &[], "Show the next space."),
    cmd("space.prev", &[], "Show the previous space."),
    cmd(
        "tab.select",
        &[opt("index"), opt("id")],
        "Show a tab (by position in the space, or id).",
    ),
    cmd(
        "tab.settle",
        &[opt("id")],
        "Put a tab away on this screen (default: the shown one): out of the lists, still running. It comes back when shown or when an agent in it needs you.",
    ),
    cmd(
        "tab.unsettle",
        &[opt("id")],
        "Bring a settled tab back to the lists.",
    ),
    cmd("tab.next", &[], "Show the next tab."),
    cmd("tab.prev", &[], "Show the previous tab."),
    cmd(
        "pane.zoom",
        &[opt("pane")],
        "Show only this pane of its tab, or all again.",
    )
    .uses_pane(Pane::Implicit),
    cmd(
        "pane.rename",
        &[opt("pane"), opt("name")],
        "Name a pane (default: the focused one; asks the person when no name; an empty name: unnamed again).",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::Implicit),
    cmd(
        "pane.focus",
        &[opt("pane"), opt("terminal")],
        "Focus a pane (or the pane showing a terminal).",
    ),
    cmd(
        "pane.go",
        &[req("direction")],
        "Focus the pane or focusable mod to the \"left\", \"right\", \"up\" or \"down\".",
    )
    .uses_pane(Pane::Direction),
    cmd(
        "pane.resize",
        &[req("direction"), opt("pane"), opt("px")],
        "Move the border of a pane (default: the focused one) \"left\", \"right\", \"up\" or \"down\" by px (default 40), like dragging the divider.",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::Implicit),
    cmd(
        "pane.swap",
        &[opt("direction"), opt("pane"), opt("target")],
        "Swap a pane (default: the focused one) with its neighbor in a direction, or with another pane of its tab (target). Give exactly one of direction or target.",
    )
    .writes(Document::TargetSpace)
    .uses_pane(Pane::Implicit),
    cmd(
        "terminal.peek",
        &[req("terminal")],
        "Peek at a running terminal over the tab, with keep-as-tab and close controls.",
    ),
    cmd(
        "terminal.show",
        &[opt("terminal"), opt("pane")],
        "Show a terminal in a pane for now, in place of its own (no terminal: back).",
    )
    .uses_pane(Pane::Implicit),
    cmd(
        "terminal.select_all",
        &[opt("terminal")],
        "Select a terminal's whole screen and scrollback (default: the focused one), ready to copy. On the alternate screen, select only that screen.",
    ),
    cmd(
        "terminal.select",
        &[opt("terminal"), opt("at"), opt("to"), opt("mode")],
        "Start a terminal selection (default: the focused one), replacing the old selection. at defaults to \"cursor\" or takes {row, col}: zero-based cells, rows from the top of the history including the active screen. mode is \"cell\" (default), \"word\" or \"line\" (like double/triple click). With to: {row, col}, the endpoints are exact and the view follows to. Line mode with to selects whole screen rows. Mods read the inclusive endpoints from focused().selection or terminals(); selection.end is the moving end.",
    ),
    cmd(
        "terminal.adjust_selection",
        &[opt("terminal"), req("direction")],
        "Move the selection's moving end: left, right, up, down, page_up, page_down, home, end, line_start or line_end. The view follows the moving end. Fails if there is no selection. Defaults to the focused terminal.",
    ),
    cmd(
        "terminal.clear_selection",
        &[opt("terminal")],
        "Clear a terminal's selection (default: the focused one).",
    ),
    cmd(
        "terminal.copy",
        &[],
        "Copy the focused terminal's selection. With nothing selected, that key goes to the program.",
    ),
    cmd(
        "terminal.scroll",
        &[opt("lines"), opt("pages"), opt("to"), opt("terminal")],
        "Scroll a terminal's view of its history (default: the focused one). Give exactly one of: lines (a whole number; negative goes up, toward history), pages (a number, fractions allowed; one page is the terminal's rows), to: \"top\" (oldest history) or \"bottom\" (the live screen). This scrolls Herdr's view, not the program.",
    ),
    cmd(
        "terminal.send_key",
        &[req("keys"), opt("terminal")],
        "Send one key in keys.json syntax, such as ctrl-b, to a terminal (default: the focused one). It uses the program's current keyboard mode and goes through the same connection as typing. The terminal must have a view.",
    ),
    cmd(
        "terminal.paste",
        &[],
        "Paste into the focused terminal (copied files as if dropped; an image alone as terminal.paste_image pastes it).",
    ),
    cmd(
        "terminal.paste_image",
        &[],
        "Ctrl+V: the clipboard's image as a file on the focused terminal's machine, when that's another one; on Windows, paste clipboard text; otherwise Ctrl+V goes to the terminal.",
    ),
    cmd(
        "terminal.search",
        &[],
        "Search the focused terminal's screen and scrollback; the find bar and query stay with that terminal.",
    ),
    cmd(
        "agent.rename",
        &[req("terminal"), opt("name")],
        "Set the agent's sidebar name (asks the person when no name; an empty name restores its automatic label).",
    ),
    cmd(
        "agent.focus",
        &[req("terminal")],
        "Show an agent (sub-agents too).",
    ),
    cmd(
        "agent.next",
        &[],
        "Show the next agent, in the order the agents list shows them.",
    ),
    cmd("agent.prev", &[], "Show the previous agent."),
    cmd(
        "agent.select",
        &[req("index")],
        "Show an agent by position (1 = first), in the same navigation order as `agent.next`.",
    ),
    cmd(
        "mod.clone",
        &[req("name"), opt("as")],
        "Duplicate a mod as <name>-copy (or as).",
    ),
    cmd(
        "layout.set",
        &[req("layout")],
        "Apply click state to the layout, such as a sidebar width or active utility.",
    ),
    cmd("layout.toggle", &[req("id")], "Hide or show a layout node."),
    cmd("layout.show", &[req("id")], "Show a layout node."),
    cmd("layout.hide", &[req("id")], "Hide a layout node."),
    cmd(
        "layout.resize",
        &[req("id"), opt("px"), opt("weight")],
        "Size a layout node.",
    )
    .writes(Document::LayoutNode),
    cmd(
        "layout.resize-panel",
        &[req("id"), req("direction"), opt("px")],
        "Move the open utility's divider left or right (up or down when stacked) by px. Pass its utility id.",
    ),
    cmd(
        "layout.select",
        &[req("stack"), req("child")],
        "Show one child of a stack.",
    ),
    cmd(
        "layout.reset",
        &[opt("name")],
        "Reset a shipped layout and its clicks (the old file is kept aside).",
    ),
    cmd(
        "mod.open",
        &[req("name")],
        "Toggle a mod as the overlay its mod.json describes; calling again closes it.",
    ),
    cmd(
        "overlay.close",
        &[opt("id")],
        "Close an overlay (default: the top dialog or popup).",
    ),
    // The app.
    cmd("app.help", &[], "Toggle the keys dialog."),
    cmd("app.welcome", &[], "Show the welcome again."),
    cmd(
        "app.history",
        &[],
        "Show recent management actions and available undo choices.",
    ),
    cmd(
        "app.recently_closed",
        &[],
        "Show recently closed local panes, tabs, sessions and agents in this window.",
    ),
    cmd(
        "app.reopen",
        &[req("entry"), opt("agent"), opt("confirmed")],
        "Review reopening a closed layout with fresh shells, or a single terminal with the pi or codex conversation picker (interactive only).",
    ),
    cmd(
        "app.forget_closed",
        &[req("entry")],
        "Forget a Recently Closed entry in this window (interactive only).",
    ),
    cmd(
        "app.undo",
        &[opt("entry"), opt("confirmed")],
        "Undo a selected or the latest available management action (interactive only).",
    ),
    cmd(
        "app.settings",
        &[opt("section")],
        "Open Settings. Choose alerts or machines.",
    ),
    cmd(
        "app.test_notification",
        &[],
        "Send a test system notification now (macOS asks for permission the first time).",
    ),
    cmd(
        "app.reset",
        &[],
        "Set the current layout and keys aside and restore the defaults.",
    ),
    cmd(
        "app.restart",
        &[],
        "Restart Herdr and keep your terminals running.",
    ),
    cmd("app.quit", &[], "Quit (macOS)."),
    cmd("app.hide", &[], "Hide the app (macOS)."),
    cmd("app.hide_others", &[], "Hide other apps (macOS)."),
    cmd("app.show_all", &[], "Show all apps (macOS)."),
    cmd("window.close", &[], "Close the window (on Linux, quits)."),
    cmd("window.minimize", &[], "Minimize the window."),
    cmd("window.maximize", &[], "Maximize the window, or back."),
];
