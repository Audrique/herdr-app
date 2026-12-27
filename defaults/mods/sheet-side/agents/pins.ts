import type { Terminal } from "../../../frontend.js";
import type { AgentInfo } from "herdr";
import type { Context } from "gpui-kit";
import { hc, run } from "herdr";
import { parseJson, isArray } from "../shared/json.js";

type Pin = Pick<AgentInfo, "address" | "pinned">;

export class AgentPins {
  private readonly pendingPins = new Map<string, { pinned: boolean; accepted: boolean; visible: boolean }>();
  private readonly writingPins = new Set<string>();
  private readonly restoringPins = new Set<string>();

  visible<T extends Pin>(agent: T): T {
    const request = this.pendingPins.get(agent.address);
    if (!request?.visible) {
      return agent;
    }
    if (request.accepted && agent.pinned === request.pinned) {
      this.pendingPins.delete(agent.address);
      return agent;
    }
    return { ...agent, pinned: request.pinned };
  }

  restore(all: Array<Pick<Terminal, "address" | "state" | "labels">>) {
    const stored = localStorage.getItem("agents.pendingPins");
    if (!stored) {
      return;
    }
    let raw: unknown;
    try {
      raw = parseJson(stored);
    } catch {
      raw = null;
    }
    if (!isArray(raw)) {
      localStorage.setItem("agents.pendingPins", "[]");
      return;
    }
    if (raw.length === 0) {
      return;
    }
    const live = new Map(
      all.flatMap((terminal) => (terminal.state === "live" ? [[terminal.address, terminal] as const] : [])),
    );
    // The core's label is the confirmation, even if the write was sent earlier.
    const pending = raw.filter((address) => {
      if (typeof address !== "string" || !address) {
        return false;
      }
      const terminal = live.get(address);
      if (!terminal || terminal.labels?.["herdr.pinned"]) {
        this.restoringPins.delete(address);
        return !terminal;
      }
      if (!this.restoringPins.has(address)) {
        this.restoringPins.add(address);
        run("terminal.pin", { terminal: address, pinned: true });
      }
      return true;
    });
    if (pending.length !== raw.length) {
      localStorage.setItem("agents.pendingPins", JSON.stringify(pending));
    }
  }

  toggle(agent: Pin, cx: Context) {
    const request = this.pendingPins.get(agent.address);
    this.writePin(agent.address, !(request?.visible ? request.pinned : agent.pinned), cx);
  }

  private writePin(address: string, pinned: boolean, cx: Context) {
    const request = { pinned, accepted: false, visible: true };
    this.pendingPins.set(address, request);
    cx.notify();
    // The feedback can expire while an older request still holds up this one.
    cx.timer.after(4000, (cx) => {
      if (this.pendingPins.get(address) !== request) {
        return;
      }
      request.visible = false;
      if (request.accepted) {
        this.pendingPins.delete(address);
      }
      cx.notify();
    });

    // Use the same core label as terminal.pin, with a result we can check.
    // Serialize clicks on one row so a slow pin cannot overwrite a newer unpin.
    if (this.writingPins.has(address)) {
      return;
    }
    this.writingPins.add(address);
    cx.spawn(async (cx) => {
      try {
        for (let next = this.pendingPins.get(address); next; next = this.pendingPins.get(address)) {
          let accepted = false;
          try {
            const result = await hc(["label", address, `herdr.pinned=${next.pinned ? "1" : ""}`]);
            accepted = result.code === 0;
          } catch {
            accepted = false;
          }
          if (this.pendingPins.get(address) !== next) {
            continue;
          }
          if (accepted && next.visible) {
            next.accepted = true;
          } else {
            this.pendingPins.delete(address);
          }
          cx.notify();
          break;
        }
      } finally {
        this.writingPins.delete(address);
      }
    });
  }
}
