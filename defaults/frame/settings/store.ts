import type { Context } from "gpui-kit";
import type { Edit, SaveError, PersonalSettings } from "../../types/settings.js";
import type Settings from "./main.js";
import { appHome, notify, readTextFile, writeTextFile } from "herdr";

const path = () => `${appHome()}/settings.json`;

async function readSettings() {
  const raw = await readTextFile(path());
  try {
    const person: PersonalSettings = raw ? JSON.parse(raw) : {};
    if (person && typeof person === "object" && !Array.isArray(person)) {
      return { raw, person, broken: false };
    }
  } catch {}
  return { raw, person: {}, broken: true };
}

export const store = {
  async load() {
    const revision = (this.settingsRevision = (this.settingsRevision ?? 0) + 1);
    try {
      const { person, broken } = await readSettings();
      if (this.settingsRevision === revision) {
        Object.assign(this, { person, broken, readError: null });
      }
    } catch (error) {
      if (this.settingsRevision === revision) {
        this.readError = `Cannot read settings.json. ${(error as Error).message}`;
      }
    }
  },

  change(edit: Edit, cx: Context, control?: string) {
    if (control) {
      delete (this.settingsErrors ??= {})[control];
    }
    cx.spawn(async (cx) => {
      const pending = (this.pendingSave ?? Promise.resolve()).then(() => this.save(edit));
      this.pendingSave = pending;
      const failed = await pending;
      if (this.pendingSave === pending) {
        this.pendingSave = null;
      }
      if (failed && control) {
        this.settingsErrors![control] = [failed.title, failed.body].filter(Boolean).join(". ");
      } else if (failed) {
        notify({ ...failed, level: "error" });
      }
      cx.notify();
    });
  },

  // Reapply the change to the latest text if another writer wins.
  async save(edit: Edit): Promise<SaveError | null> {
    let error: unknown;
    for (let attempt = 0; attempt < 3; attempt++) {
      let raw: string | null, next: PersonalSettings;
      try {
        const state = await readSettings();
        if (state.broken) {
          await this.load();
          return { title: "settings.json has errors: fix it first" };
        }
        ({ raw, person: next } = state);
        edit(next);
      } catch (error_) {
        return { title: "Cannot read settings.json", body: String((error_ as Error)?.message ?? error_) };
      }
      try {
        await writeTextFile(path(), JSON.stringify(next, null, 2) + "\n", raw);
        this.settingsRevision = (this.settingsRevision ?? 0) + 1;
        Object.assign(this, { person: next, broken: false, readError: null });
        return null;
      } catch (error_) {
        error = error_;
      }
    }
    return { title: "Not saved to settings.json", body: String((error as Error)?.message ?? error) };
  },
} satisfies ThisType<Settings>;
