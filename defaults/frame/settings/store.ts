import type { Context } from "gpui-kit";
import type { JsonObject } from "./shared/json.js";
import { isObject, parseJson } from "./shared/json.js";
import { appHome, notify, readTextFile, writeTextFile } from "herdr";

type Edit = (settings: JsonObject) => void;
interface SaveError {
  title: string;
  body?: string;
}
const path = () => `${appHome()}/settings.json`;
const message = (error: unknown) =>
  isObject(error) && typeof error.message === "string" ? error.message : String(error);

async function readSettings() {
  const raw = await readTextFile(path());
  try {
    const person = raw ? parseJson(raw) : {};
    if (isObject(person)) {
      return { raw, person, broken: false };
    }
  } catch {
    // Keep the original file untouched until the syntax is fixed.
  }
  return { raw, person: {}, broken: true };
}

export class SettingsStore {
  person: JsonObject = {};
  private revision = 0;
  readonly errors: Record<string, string> = {};
  broken = false;
  readError: string | null = null;
  private pending?: Promise<SaveError | null>;

  get wsl() {
    return typeof this.person.wsl === "string" ? this.person.wsl : null;
  }

  async load() {
    const revision = ++this.revision;
    try {
      const { person, broken } = await readSettings();
      if (this.revision === revision) {
        this.person = person;
        this.broken = broken;
        this.readError = null;
      }
    } catch (error) {
      if (this.revision === revision) {
        this.readError = `Cannot read settings.json. ${message(error)}`;
      }
    }
  }

  change(edit: Edit, cx: Context, control?: string) {
    if (control) {
      delete this.errors[control];
    }
    cx.spawn(async (cx) => {
      const pending = (this.pending ?? Promise.resolve()).then(() => this.save(edit));
      this.pending = pending;
      const failed = await pending;
      if (this.pending === pending) {
        this.pending = undefined;
      }
      if (failed && control) {
        this.errors[control] = [failed.title, failed.body].filter(Boolean).join(". ");
      } else if (failed) {
        notify({ ...failed, level: "error" });
      } else if (control) {
        delete this.errors[control];
      }
      cx.notify();
    });
  }

  // Reapply the change to the latest text if another writer wins.
  async save(edit: Edit): Promise<SaveError | null> {
    let error: unknown;
    for (let attempt = 0; attempt < 3; attempt++) {
      let raw: string | null, next: JsonObject;
      try {
        const state = await readSettings();
        if (state.broken) {
          await this.load();
          return { title: "settings.json has errors: fix it first" };
        }
        ({ raw, person: next } = state);
        edit(next);
      } catch (error_) {
        return { title: "Cannot read settings.json", body: message(error_) };
      }
      try {
        await writeTextFile(path(), JSON.stringify(next, null, 2) + "\n", raw);
        this.revision++;
        this.person = next;
        this.broken = false;
        this.readError = null;
        return null;
      } catch (error_) {
        error = error_;
      }
    }
    return { title: "Not saved to settings.json", body: message(error) };
  }
}
