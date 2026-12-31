import type { Shared } from "../../../frontend.js";
import type { ReviewKeys, ShortcutGroup } from "../../../types/whistle.js";

const alternatives = (...keys: Array<string>) => keys.filter(Boolean).join(" / ");
const pair = (a: string, b: string) => [a, b].filter(Boolean).join(" ");

// Each page orders its available commands once. The guide teaches other pages
// too, while the bar only needs short labels for the current cursor.
export function reviewHelp(
  view: Shared["nix-whistle.pr-view"] | undefined,
  k: ReviewKeys & { guide?: string; contentEdges?: string; rowEdges?: string },
  target: "guide" | "bar",
) {
  const groups: Array<ShortcutGroup> = [];
  const page = view?.page;
  const action = view?.action;
  const row = view?.row;
  const parent = alternatives(k.back, k.cancel);
  const back = k.cancel || k.back;

  function group(
    title: string,
    here: boolean,
    describe: (add: (shortcut: string, label: string, short?: string, primary?: string) => void) => void,
  ) {
    if (!here && target === "bar") {
      return;
    }
    const rows: ShortcutGroup["rows"] = [];
    const add = (shortcut: string, label: string, short?: string, primary = shortcut) => {
      if (target === "bar") {
        if (primary && short) {
          rows.push({ shortcut: primary, label: short });
        }
      } else if (shortcut && label) {
        rows.push({ shortcut, label });
      }
    };
    if (here && action === "progress") {
      add(k.guide ?? "", "Close this guide to see progress");
    } else if (here && view?.popup) {
      if (action !== "loading" && action !== "return" && action !== "result") {
        add(k.move, "Move between controls", "move");
        if (row === "toolbar") {
          add(k.pick, "Close without submitting", "close");
        } else {
          add(k.pick, "Activate the selected control", "select");
        }
      }
      add(k.close, "Close the merge popup", "close");
    } else if (here && row === "missing") {
      add(k.move, "Select a row", "select");
      add(parent, "Go back", "back", back);
    } else if (here && (action === "loading" || action === "return" || action === "retry" || page === "ready")) {
      if (action === "return" || row === "back") {
        add(k.pick, "Return to the previous view", "back");
      }
      if (action === "retry") {
        add(k.pick, "Retry loading pull requests", "retry");
      }
      add(parent, "Go back", "back", back);
    } else if (here && row === "summary") {
      add(k.pick, "Open the stack or linked session", "open");
      add(k.move, "Return to the tabs", "tabs");
      add(k.regions, "Switch regions and restore the selection", "region");
      add(parent, "Go back", "back", back);
    } else if (here && (row === "back" || row === "toolbar" || row === "tabs")) {
      const tabs = row === "tabs";
      const activate =
        row === "back"
          ? page === "diff"
            ? "Return to Files changed"
            : page === "files"
              ? "Return to Conversation"
              : "Return to the previous view"
          : tabs
            ? "Open the selected tab"
            : "Activate the selected control";
      add(k.pan, tabs ? "Choose a tab" : "Choose a toolbar action", tabs ? "tabs" : "toolbar");
      add(k.rowEdges ?? "", "Move to either end of this row");
      add(k.pick, activate, row === "back" ? (page === "files" ? "Conversation" : "back") : tabs ? "switch" : "select");
      add(k.regions, "Switch regions and restore the selection", "region");
      add(parent, "Go back", "back", back);
    } else {
      describe(add);
      if (
        here &&
        title !== "Visual Line" &&
        ["list", "detail", "files", "stack", "diff", "browse"].includes(page ?? "")
      ) {
        add(k.contentEdges ?? "", view?.lines ? "Extend to the edge of this hunk" : "First or last content item");
      }
      if (title !== "Visual Line" && title !== "File browser" && !view?.lines) {
        add(k.regions, "Move between content, tabs and toolbar", "region");
      }
    }
    if (rows.length) {
      groups.push({ title: "Pull requests · " + title, here, rows });
    }
  }

  group("Diff", page === "diff", (add) => {
    add(k.previous, "Previous file", "files", pair(k.previous, k.next));
    add(k.next, "Next file");
    const selected = page === "diff" ? row : undefined;
    if (selected === "back") {
      add(k.pick, "Return to Files changed", "back");
    } else if (selected === "thread") {
      add(alternatives(k.pick, k.type), "Open the selected thread", "thread", k.pick || k.type);
    } else if (selected !== "heading") {
      add(k.visual, view?.lines ? "Cancel Visual Line" : "Start Visual Line", "select");
      add(
        alternatives(k.pick, k.type, k.comment),
        view?.lines ? "Comment on the selection" : "Draft a comment on a code line",
        k.visual ? undefined : "comment",
        k.comment || k.pick || k.type,
      );
    }
    add(
      k.move,
      view?.lines ? "Extend selection within this hunk" : "Move between lines and threads",
      selected === "heading" ? "move" : undefined,
    );
    if (page !== "diff" || view?.hunks !== false) {
      add(k.before, "Previous hunk", view?.hunks ? "hunks" : undefined, pair(k.before, k.after));
      add(k.after, "Next hunk");
    }
    add(k.pan, "Pan left / right");
    add(k.rowEdges ?? "", "Pan to either edge without changing lines");
    add(k.files, "Browse files without leaving the diff", "browse");
    add(k.review, "Review local comments", "review");
    add(k.cancel, view?.lines ? "Cancel selection" : "Back to the previous view", "back", back);
  });
  group("File browser", page === "browse", (add) => {
    if (page !== "browse" || action === "batches") {
      add(k.pan, "Previous / next batch on PRs with over 100 files", "batch");
    }
    add(k.move, "Choose a changed file", action === "batches" ? undefined : "files");
    add(k.type, "Filter by current or previous path", "filter");
    add(k.pick, "Open selected file", "open");
    add(k.cancel, "Keep reading the current file", "back", back);
    add(k.files, "Close the file browser");
  });
  group("Visual Line", typeof view?.pulls === "number", (add) => {
    add(k.move, "Extend or shrink the PR selection");
    add(k.skip, "Skip or restore the current PR");
    if (view?.pulls !== 0) {
      add(k.merge, "Review merging selected PRs");
      add(k.close, "Review closing selected PRs on GitHub");
    }
    add(k.cancel, "Cancel selection");
  });
  group("Session list", (page === "list" && typeof view?.pulls !== "number") || page === "ready", (add) => {
    add(k.move, "Choose a PR, stack or section", "PRs");
    add(k.pick, "Open a PR, review a stack or toggle a group", "open");
    add(k.visual, "Select open PRs", "select");
    if (action === "merge") {
      add(k.merge, "Review merge options for this PR or stack", "merge");
    }
    add(k.refresh, "Refresh the list from GitHub", "refresh");
    add(parent, "Return to the panel frame", "back", back);
  });
  group("Selected PRs", page === "batch", (add) => {
    if (action === "result") {
      add(parent, "Return to pull requests", "back", back);
      return;
    }
    add(k.move, "Inspect selected PRs and actions", "move");
    add(k.pick, "Activate the selected action", "choose");
    add(parent, "Go back without submitting", "back", back);
  });
  group("Conversation", page === "detail", (add) => {
    add(k.files, "Jump to Files changed", "files");
    if (page !== "detail" || action === "merge") {
      add(k.merge, "Review merge options when available", "merge");
    }
    add(k.move, "Move between actions, checks and reviews");
    add(k.pick, "Activate the selected tab or action");
    add(k.review, "Review local comments", "review");
    add(k.type, "Draft a comment", "comment");
    add(k.refresh, "Refresh this PR from GitHub", "refresh");
    add(parent, "Return to the previous view", "back", back);
  });
  group("Files changed", page === "files", (add) => {
    add(k.move, "Choose a file or another batch", "files");
    add(k.pick, "Open the selected file or batch", row === "file" ? "diff" : undefined);
    add(k.files, "Open the file browser and diff", "browse");
    add(k.review, "Review local comments");
    add(k.type, "Draft a comment on the PR");
    add(parent, "Return to Conversation", "back", back);
  });
  group("Stack", page === "stack", (add) => {
    if (page !== "stack") {
      add(k.pick, "Review creating or extending a stack from its action");
    } else if (action === "extend") {
      add(k.stackAction, "Review additions from the action below the last layer", "add to stack");
    } else if (action === "create") {
      add(k.stackAction, "Review creating a GitHub stack below the last layer", "create stack");
    }
    add(k.move, "Move between layers", "layers");
    add(k.pick, "Open a layer or review the selected action", "open");
    add(parent, "Return without changing the stack", "back", back);
  });
  group("Merge options", page === "merge", (add) => {
    add(k.move, "Choose a merge method", "method");
    add(k.pick, "Review the choice before confirming", "review");
    add(parent, "Return without merging", "back", back);
  });
  group("Confirmations", page === "confirm" || page === "confirm-action" || page === "deliver", (add) => {
    add(k.move, "Move from Cancel to the action", "move");
    if (row === "commit") {
      add(alternatives(k.type, k.pick), "Edit the selected commit field", "edit", k.type || k.pick);
    } else {
      add(k.pick, "Activate the selected choice", "choose");
    }
    add(parent, "Cancel and go back", "cancel", back);
  });
  group("Links and comments", page === "link" || page === "edit" || page === "conversation", (add) => {
    add(k.type, "Enter a link or edit a comment", page === "link" ? "link" : page === "edit" ? "edit" : "reply");
    add(k.pick, "Choose an action", page === "link" ? "open" : undefined);
    if (page !== "link") {
      add(k.review, "Review local comments", "review");
    }
    add(parent, "Return to the previous view", "back", back);
    if (page === "edit" && row === "buttons") {
      add(k.pan, "Choose a comment action", "move");
      add(k.rowEdges ?? "", "Move to either end of this row");
    } else {
      add(k.move, "Move through comments and actions", page === "link" ? undefined : "move");
    }
  });
  group("Review and handoff", page === "review" || page === "agents", (add) => {
    add(k.move, "Select a draft, agent or action", page === "review" ? "drafts" : "agents");
    add(k.pick, "Open a draft or review a delivery", "open");
    add(parent, "Return to the previous view", "back", back);
  });
  return groups;
}
