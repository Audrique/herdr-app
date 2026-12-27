import type { Context } from "gpui-kit";
import type { Agent, Calendar } from "../../../types/automations.js";
import type { Field } from "../rule-form.js";
import { fields } from "../rule-form.js";
import { describe, weekdays } from "../calendar.js";
import type { Form, Page, Row } from "./pages.js";
import { page, row } from "./pages.js";

interface FormActions {
  show(p: Page, cx: Context): void;
  back(cx: Context): void;
  branchSource(space: string): { name: string; folder: string };
  chooseFolder(cx: Context): void;
  save(cx: Context, p: Form): void;
}

export const agents = new Map<Agent, string>([
  ["codex", "Codex"],
  ["pi", "Pi"],
  ["claude", "Claude Code"],
  ["custom", "Custom command"],
]);
const schedules = new Map<Calendar["kind"], string>([
  ["days", "Every N days"],
  ["weekly", "Days of the week"],
  ["once", "Once"],
]);
const field = (id: Field) => ({ id, title: fields[id][0], input: true });

export function weekdayRows(panel: Pick<FormActions, "back">, form: Form): Array<Row> {
  return [
    ...weekdays.map((name, i) =>
      row(
        name,
        name,
        () => {
          form.days = form.days.includes(i)
            ? form.days.filter((d) => d !== i)
            : [...form.days, i].sort((a, b) => a - b);
        },
        null,
        form.days.includes(i) ? "✓" : "",
      ),
    ),
    row("done", "Done", (cx) => panel.back(cx)),
  ];
}

export function formRows(panel: FormActions, p: Form): Array<Row> {
  const choice = <T extends string>(
    key: string,
    title: string,
    values: ReadonlyMap<T, string>,
    current: T,
    apply: (value: T) => void,
  ) => {
    const keys = [...values.keys()];
    const at = keys.indexOf(current);
    return {
      id: key,
      title,
      note: values.get(current),
      tag: "‹   ›",
      cycle: (step: number) => apply(keys[Math.max(0, Math.min(keys.length - 1, at + step))]),
      action: (cx: Context) => {
        const choices = Array.from(values, ([id, label]) =>
          row(
            id,
            label,
            (cx) => {
              apply(id);
              panel.back(cx);
            },
            null,
            current === id ? "✓" : "",
          ),
        );
        panel.show({ ...page("options", title, p), at, choices }, cx);
      },
    };
  };

  const session = p.branch && { branch: p.branch, ...panel.branchSource(p.branch.space) };
  const rows: Array<Row> = [field("name"), field("prompt")];
  if (session) {
    rows.push(row("watch", "PR opened · " + session.name, null, describe(session.branch)));
  } else {
    rows.push(
      choice("mode", "Schedule", schedules, p.mode, (mode) => {
        p.mode = mode;
      }),
    );
    if (p.mode === "days") {
      rows.push(field("every"));
    } else if (p.mode === "weekly") {
      rows.push(
        row(
          "days",
          "Weekdays",
          (cx) => panel.show({ ...page("days", "Choose weekdays"), parent: p }, cx),
          p.days.map((i) => weekdays[i]).join(", ") || "None",
        ),
      );
    }
    rows.push(field("start"), field("time"));
  }
  rows.push(
    choice("agent", "Agent", agents, p.agent, (agent) => {
      p.agent = agent;
    }),
  );
  if (p.agent === "custom") {
    rows.push(field("command"));
  }
  rows.push(field("model"), field("effort"), field("stop"));
  if (session) {
    rows.push(row("path", "Working folder", null, session.folder));
  } else {
    rows.push(
      field("cwd"),
      row("folder", "Choose folder…", (cx) => panel.chooseFolder(cx)),
    );
  }
  rows.push(
    row(
      "save",
      p.rule ? "Save changes" : "Save and enable",
      (cx) => panel.save(cx, p),
      p.branch ? "Poll GitHub every minute via gh" : "Local time · catch up once",
    ),
  );
  return rows;
}
