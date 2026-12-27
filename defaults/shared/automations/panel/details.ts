import type { Context } from "gpui-kit";
import type { Rule, Run } from "../../../types/automations.js";
import { describe, schedule, stamp } from "../calendar.js";
import { agents } from "./form.js";
import type { Page, Row } from "./pages.js";
import { page, row } from "./pages.js";

interface DetailActions {
  show(p: Page, cx: Context): void;
  edit(cx: Context, rule: Rule): void;
  toggle(cx: Context, rule: Rule): void;
  runNow(rule: Rule): void;
  output(cx: Context, run: Pick<Run, "id"> & { address?: string }): void;
}

export function ruleSummary(r: Rule, sessionOpen: (id: string) => boolean) {
  const { trigger } = r;
  const description = describe(trigger);
  const state = r.active ? "Running" : !r.enabled ? "Paused" : r.error ? "Check rule" : null;
  if (trigger.kind === "pr") {
    return {
      description,
      status: state ?? (sessionOpen(trigger.space) ? "Watching" : "No session"),
      upcoming: "PR opened · " + description,
    };
  }
  const { next, due } = schedule(trigger, r.since, r.last, Date.now());
  return {
    description,
    status: state ?? (due !== null ? "Due" : next === null ? "Complete" : "Enabled"),
    upcoming: r.enabled && next !== null ? "Next · " + stamp(next) : description,
  };
}

export function detailRows(
  panel: DetailActions,
  p: Page,
  r: Rule,
  summary: ReturnType<typeof ruleSummary>,
  address?: string,
) {
  const { active, enabled } = r;
  const scheduled = r.trigger.kind !== "pr";
  const rows: Array<Row> = [row("edit", "Edit rule", (cx) => panel.edit(cx, r), summary.upcoming, summary.status)];
  if (scheduled && !active) {
    rows.push(row("run", "Run now", () => panel.runNow(r), "Leaves the schedule unchanged"));
  }
  rows.push(row(enabled ? "pause" : "resume", enabled ? "Pause" : "Resume", (cx) => panel.toggle(cx, r)));
  if (scheduled) {
    rows.push(
      row(
        "artifacts",
        "Artifacts",
        (cx) =>
          panel.show(
            {
              ...page("archive", r.name + " · Artifacts", p),
              taskId: r.id,
              dirty: true,
            },
            cx,
          ),
        "All Briefs for this task",
        "View ›",
      ),
    );
  }
  if (!active) {
    rows.push(row("delete", "Delete…", (cx) => panel.show({ ...page("delete", "Delete rule?", p), rule: r }, cx)));
  }
  if (r.error) {
    rows.push({ id: "error", text: r.error });
  }
  rows.push(
    { id: "summary", text: [agents.get(r.agent), r.model, r.effort].filter(Boolean).join(" · ") + "\n" + r.cwd },
    { id: "instructions", text: r.prompt + (r.stop ? "\nStop when: " + r.stop : "") },
    { id: "history", text: "Recent runs" },
  );
  if (active) {
    rows.push(
      row(
        "live-" + active.id,
        "Running",
        address ? (cx) => panel.output(cx, { id: active.id, address }) : null,
        stamp(active.started),
        address ? "Output ›" : "",
      ),
    );
  } else if (!r.history.length) {
    rows.push({ id: "empty", text: "No recent runs." });
  }
  for (const run of r.history) {
    rows.push(
      row(
        run.id,
        run.status,
        run.address ? (cx) => panel.output(cx, run) : null,
        stamp(run.started) + " · " + run.reason,
        run.address ? "Output ›" : "",
      ),
    );
  }
  return rows;
}
