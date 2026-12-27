import {
  checkCore,
  coreData,
  coreIssue,
  herdFailure,
  herdStatus,
  listMachines,
} from "../../shared/desktop/machines.js";
import { herdEnabled, dismiss } from "../../shared/desktop/host-options.js";
import { neighbor } from "../../shared/input/selection.js";
import type { Context, Task } from "gpui-kit";
import type { Machine, Member, HerdStatus } from "../../../../types/settings.js";
import type { SettingsUI } from "../../ui.js";
import { WslPicker } from "../wsl.js";
import { InputState } from "gpui-base";
import { hc, settings, openOverlay, window } from "herdr";
import { inventory, sameEntry } from "./inventory.js";
import type { SshEntry } from "./inventory.js";

interface Navigation {
  open(member: Member, cx: Context): void;
  removed(key: string, cx: Context): void;
}

type Edit = { entry: SshEntry; action: "rename" | "rm" };

export class Devices {
  readonly ui: SettingsUI;
  readonly navigation: Navigation;
  readonly wsl: WslPicker;
  readonly renameInput = InputState.new();
  machineList: Array<Machine> | null = null;
  readonly machineBusy = new Map<string, Edit["action"]>();
  machineError?: string | null;
  machineNotice?: string;
  private machineLoad?: Promise<void> | null;
  private machinePoll?: Task | null;
  edit: Edit | { action: "confirm"; key: string } | null = null;
  private copyReset?: Task | null;
  copied?: string | null;
  herd?: HerdStatus | null;
  herdBusy = false;
  readonly errors = new Map<string, string>();

  constructor(ui: SettingsUI, navigation: Navigation) {
    this.ui = ui;
    this.navigation = navigation;
    this.wsl = new WslPicker(ui);
    ui.keys.registerInputs({ name: this.renameInput });
    this.renameInput.on("change", (_e, cx) => cx.notify());
    this.renameInput.on("submit", (_e, cx) => {
      const edit = this.machineEdit;
      if (edit?.action === "rename") {
        this.save(edit, cx);
      }
    });
  }

  get inventory() {
    return inventory(this.machineList ?? [], this.herd, herdEnabled());
  }

  get machineEdit() {
    return this.edit?.action === "confirm" ? null : this.edit;
  }

  get browsing() {
    return !this.wsl.open && !this.machineEdit;
  }

  cancelEdit(expected = this.edit) {
    if (!this.edit || expected !== this.edit) {
      return false;
    }
    this.edit = null;
    return true;
  }

  enter(cx: Context) {
    cx.spawn(async (cx) => {
      await Promise.all([this.loadMachines(), window()?.platform === "windows" && this.wsl.load()]);
      cx.notify();
    });
    this.machinePoll = cx.timer.every(3000, (cx) => {
      if (!this.machinePoll || !window()?.visible || this.herdBusy || this.machineBusy.size) {
        return;
      }
      cx.spawn(async (cx) => {
        await this.loadMachines();
        cx.notify();
      });
    });
  }

  leave() {
    this.machinePoll?.cancel();
    this.machinePoll = null;
    this.copyReset?.cancel();
    this.copyReset = null;
    this.copied = null;
  }

  copy(text: string, cx: Context) {
    cx.write_to_clipboard(text);
    this.copyReset?.cancel();
    this.copied = text;
    this.copyReset = cx.timer.after(1800, (cx) => {
      this.copied = null;
      cx.notify();
    });
    cx.notify();
  }

  openMachineAdd(tab?: string, herdSsh?: { name: string; target: string; existing: boolean }) {
    const { width } = globalThis.window.viewport_size();
    const zoom = settings().zoom;
    dismiss();
    openOverlay({
      mod: "machine-add",
      kind: "dialog",
      modal: true,
      width: Math.min(920, Math.max(1, width / zoom - 24)),
      props: { from: "settings", tab, herdSsh },
    });
  }

  private loadMachines() {
    if (!this.machineLoad) {
      this.machineLoad = this.readMachines().finally(() => {
        this.machineLoad = null;
      });
    }
    return this.machineLoad;
  }

  private async readMachines() {
    const [snapshot, status] = await Promise.all([
      listMachines(hc)
        .then((list) => ({ list, error: null }))
        .catch((error: unknown) => ({ list: this.machineList, error: String(error) })),
      herdEnabled() ? hc(["--json", "network", "status"]).then(coreData).then(herdStatus).catch(herdFailure) : null,
    ]);
    this.machineList = snapshot.list;
    this.machineError = snapshot.error;
    this.herd = status;
    if (this.machineEdit && !this.current(this.machineEdit.entry)) {
      this.cancelEdit();
    }
  }

  private async refreshMachines() {
    await this.machineLoad;
    await this.loadMachines();
  }

  current(entry: SshEntry) {
    return this.inventory.ssh.find((row) => sameEntry(row, entry));
  }

  begin(entry: SshEntry, action: Edit["action"], cx: Context) {
    if (!this.current(entry) || (action === "rm" && entry.shadow) || this.machineBusy.has(entry.machine.name)) {
      return;
    }
    this.edit = { entry, action };
    if (action === "rename") {
      const { name } = entry.machine;
      this.renameInput.set_value(name);
      this.renameInput.set_selected_range({ start: 0, end: name.length });
      this.ui.keys.field = "name";
      this.renameInput.focus();
      cx.notify();
    } else {
      this.ui.keys.move("cancel", cx);
    }
  }

  machineKey(key: string, cx: Context) {
    const edit = this.machineEdit;
    const keys = this.ui.keys;
    if (!edit || !key || keys.typing) {
      return;
    }
    const rename = edit.action === "rename";
    if (key === "enter") {
      if (keys.field === "cancel") {
        this.cancel(edit, cx);
      } else if (keys.field === "save" || (rename && keys.field === "name")) {
        this.save(edit, cx);
      }
      return;
    }
    const row = rename ? ["name", "cancel", "save"] : ["cancel", "save"];
    keys.move(neighbor([row], keys.field, key), cx);
  }

  cancel(edit: Edit, cx: Context) {
    if (this.cancelEdit(edit)) {
      this.ui.keys.move("section", cx);
    }
  }

  save(edit: Edit, cx: Context) {
    if (this.edit !== edit || !this.current(edit.entry)) {
      return;
    }
    const { action, entry } = edit;
    const { name } = entry.machine;
    const next = action === "rename" ? this.renameInput.value().trim() : "";
    if (this.machineBusy.has(name) || (action === "rename" && (!next || next === name))) {
      return;
    }
    this.machineBusy.set(name, action);
    const key = "ssh:" + name;
    this.errors.delete(key);
    this.cancel(edit, cx);
    cx.spawn(async (cx) => {
      try {
        const args = ["machine", action, name];
        if (action === "rename") {
          args.push(next);
        }
        checkCore(await hc(args));
        this.machineNotice =
          action === "rename" ? `Renamed ${name} to ${next}.` : `Removed ${name}. Its terminals keep running there.`;
      } catch (error) {
        this.errors.set(key, String(error));
      } finally {
        await this.refreshMachines();
        this.machineBusy.delete(name);
        cx.notify();
      }
    });
  }

  confirm(key: string, cx: Context) {
    if (!this.herdBusy) {
      this.edit = { action: "confirm", key };
      cx.notify();
    }
  }

  herdAction(args: Array<string>, cx: Context, key: string, removed?: string) {
    if (this.herdBusy) {
      return;
    }
    const errors = this.errors;
    errors.delete(key);
    this.herdBusy = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        checkCore(await hc(["--json", ...args]));
        await this.refreshMachines();
        if (removed) {
          this.navigation.removed(removed, cx);
        }
      } catch (error) {
        errors.set(key, coreIssue(error).message);
      } finally {
        this.herdBusy = false;
        cx.notify();
      }
    });
  }
}
