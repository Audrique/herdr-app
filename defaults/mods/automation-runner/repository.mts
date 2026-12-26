// Runs in the local helper, off the UI thread. No clone, remote lookup or
// report index. Tracking and untracked files in the checkout have equal status.
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  accessSync,
  closeSync,
  constants,
  fstatSync,
  linkSync,
  lstatSync,
  mkdirSync,
  openSync,
  readFileSync,
  readSync,
  readdirSync,
  realpathSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { basename, dirname, isAbsolute, join, resolve } from "node:path";
import { homedir } from "node:os";
import type { ArchivePage, Brief, RunInfo } from "../../types/artifacts.js";
import { briefPath, MAX_BYTES, parseBrief, utcStart, validId } from "./brief.mjs";

const pageSize = 30;
const namePattern = /^(\d{8}T\d{6}Z)--([a-z0-9][a-z0-9_-]{0,79})\.md$/;
const stat = (path: string) => lstatSync(path, { throwIfNoEntry: false });

const alreadyExists = (error: unknown) =>
  typeof error === "object" && error !== null && "code" in error && error.code === "EEXIST";

function spaceList(value: unknown): value is Array<unknown> {
  return Array.isArray(value);
}

// A scheduled task can run in any folder. Resolve this once per request from
// the saved local project list, never from that task or the focused terminal.
export function location(appHome: string, override = process.env.HERDR_ARTIFACTS_DIR): string {
  if (override) {
    return override;
  }
  const file = join(appHome, "spaces.json");
  const siblings = new Set<string>();
  if (stat(file)) {
    let spaces: unknown;
    try {
      spaces = JSON.parse(readFileSync(file, "utf8"));
      if (!spaceList(spaces)) {
        throw Error();
      }
    } catch {
      throw Error("Cannot read spaces.json. Fix it or set HERDR_ARTIFACTS_DIR to the agent-artifacts checkout.");
    }
    for (const space of spaces) {
      if (
        typeof space !== "object" ||
        space === null ||
        !("folder" in space) ||
        typeof space.folder !== "string" ||
        ("machine" in space && space.machine)
      ) {
        continue;
      }
      const path = space.folder.replace(/^~(?=\/)/, () => homedir());
      if (isAbsolute(path) && basename(resolve(path)) === "herdr-app") {
        siblings.add(join(dirname(resolve(path)), "agent-artifacts"));
      }
    }
  }
  if (siblings.size > 1) {
    throw Error("Several herdr-app Spaces found. Set HERDR_ARTIFACTS_DIR to your agent-artifacts checkout.");
  }
  return [...siblings][0] ?? join(homedir(), "agent-artifacts");
}

export function checkout(requested: string) {
  if (!isAbsolute(requested) || basename(resolve(requested)) !== "agent-artifacts") {
    throw Error("Set HERDR_ARTIFACTS_DIR to the absolute path of your agent-artifacts checkout.");
  }
  const root = resolve(requested);
  try {
    if (!stat(root)?.isDirectory()) {
      throw Error();
    }
    const meta = stat(join(root, ".git"));
    if (!meta?.isDirectory() && !meta?.isFile()) {
      throw Error();
    }
    const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith("GIT_")));
    const top = execFileSync("git", ["-C", root, "rev-parse", "--show-toplevel"], {
      encoding: "utf8",
      timeout: 5000,
      stdio: ["ignore", "pipe", "ignore"],
      env,
    }).trimEnd();
    const canonical = realpathSync(root);
    if (canonical === realpathSync(top)) {
      return canonical;
    }
  } catch {
    // Don't expose Git output, remotes or credentials in a notification.
  }
  throw Error(
    "Scheduled Briefs require a Git checkout at " +
      root +
      ". Clone your private agent-artifacts there or set HERDR_ARTIFACTS_DIR.",
  );
}

// Never follow a report, task directory or scheduled/ symlink out of the checkout.
function folder(parent: string, name: string, create = false) {
  const path = join(parent, name);
  if (create && !stat(path)) {
    try {
      mkdirSync(path, { mode: 0o700 });
    } catch (error) {
      if (!alreadyExists(error)) {
        throw error;
      }
    }
  }
  const found = stat(path);
  if (!found) {
    return;
  }
  if (!found.isDirectory() || realpathSync(path) !== path) {
    throw Error("Unsafe artifact folder: " + name);
  }
  return path;
}

function taskFolder(root: string, taskId: string, create = false) {
  if (!validId(taskId)) {
    throw Error("Invalid task ID.");
  }
  const scheduled = folder(root, "scheduled", create);
  if (scheduled) {
    return folder(scheduled, taskId, create);
  }
}

function paths(root: string, taskId?: string) {
  if (taskId !== undefined && !validId(taskId)) {
    throw Error("Invalid task ID.");
  }
  const scheduled = folder(root, "scheduled");
  if (!scheduled) {
    return [];
  }
  const tasks =
    taskId === undefined
      ? readdirSync(scheduled, { withFileTypes: true })
          .filter((d) => d.isDirectory() && validId(d.name))
          .map((d) => d.name)
      : [taskId];
  const found: Array<{ path: string; name: string }> = [];
  for (const id of tasks) {
    const dir = taskFolder(root, id);
    if (!dir) {
      continue;
    }
    for (const file of readdirSync(dir, { withFileTypes: true })) {
      if (file.isFile() && namePattern.test(file.name)) {
        found.push({ name: file.name, path: "scheduled/" + id + "/" + file.name });
      }
    }
  }
  return found.sort((a, b) => b.name.localeCompare(a.name) || a.path.localeCompare(b.path));
}

function readFile(path: string) {
  const info = stat(path);
  if (!info?.isFile() || info.size > MAX_BYTES) {
    throw Error("Missing or oversized Brief.");
  }
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    if (!fstatSync(fd).isFile()) {
      throw Error("Invalid Brief file.");
    }
    const buffer = Buffer.alloc(MAX_BYTES + 1);
    let used = 0;
    while (used < buffer.length) {
      const n = readSync(fd, buffer, used, buffer.length - used, null);
      if (!n) {
        break;
      }
      used += n;
    }
    if (used > MAX_BYTES) {
      throw Error("Oversized Brief.");
    }
    return new TextDecoder("utf-8", { fatal: true }).decode(buffer.subarray(0, used));
  } finally {
    closeSync(fd);
  }
}

function read(root: string, path: string): Brief {
  const parts = path.split("/");
  if (parts.length !== 3 || parts[0] !== "scheduled" || !namePattern.test(parts[2])) {
    throw Error("Invalid Brief path.");
  }
  const dir = taskFolder(root, parts[1]);
  if (!dir) {
    throw Error("Brief no longer available.");
  }
  const brief = parseBrief(readFile(join(dir, parts[2])));
  if (brief.path !== path) {
    throw Error("Brief identity does not match its path.");
  }
  return brief;
}

function optional(root: string, path: string) {
  try {
    return read(root, path);
  } catch {
    return undefined;
  }
}

export function list(root: string, taskId: string | undefined, offset: number): ArchivePage {
  const entries = paths(root, taskId);
  const total = entries.length;
  const start = Number.isSafeInteger(offset) && offset >= 0 && offset < total ? offset : 0;
  const slice = entries.slice(start, start + pageSize);
  const items = slice.flatMap(({ path }) => {
    const report = optional(root, path);
    if (!report) {
      return [];
    }
    const { id, task, taskId, time, title, conclusion } = report;
    return [{ path, id, task, taskId, time, title: title.slice(0, 200), conclusion: conclusion.slice(0, 240) }];
  });
  return { root, items, total, pageSize, offset: start, skipped: slice.length - items.length };
}

export function detail(root: string, path: string) {
  const report = read(root, path);
  if (report.previous && report.metric) {
    const prior = paths(root, report.taskId).filter((f) => namePattern.exec(f.name)?.[2] === report.previous);
    const before = prior.length === 1 ? optional(root, prior[0].path) : undefined;
    if (
      before?.metric &&
      before.time < report.time &&
      before.metric.label === report.metric.label &&
      before.metric.unit === report.metric.unit
    ) {
      report.comparison = Number((report.metric.value - before.metric.value).toFixed(4));
    }
  }
  return report;
}

export function prepare(root: string, run: RunInfo) {
  const dest = briefPath(run.taskId, run.id, run.started);
  const dir = taskFolder(root, run.taskId, true);
  if (!dir) {
    throw Error("The Brief destination disappeared.");
  }
  accessSync(dir, constants.W_OK);
  const entries = paths(root, run.taskId);
  if (entries.some((f) => namePattern.exec(f.name)?.[2] === run.id) || stat(join(root, dest))) {
    throw Error("This run already has a Brief. Check the existing report.");
  }
  const start = Date.parse(utcStart(run.started));
  for (const entry of entries) {
    const prior = optional(root, entry.path);
    if (prior && prior.time < start) {
      return { id: prior.id, path: prior.path };
    }
  }
}

// Link an already complete file into place. A concurrent writer wins over
// a late retry, even if it created the destination after our preflight.
export function publish(root: string, run: RunInfo, source: string) {
  const path = briefPath(run.taskId, run.id, run.started);
  if (parseBrief(source).path !== path) {
    throw Error("Unexpected Brief identity.");
  }
  const dir = taskFolder(checkout(root), run.taskId);
  if (!dir) {
    throw Error("The Brief destination disappeared.");
  }
  const dest = join(root, path);
  const tmp = join(dir, ".brief-" + randomUUID());
  const fd = openSync(tmp, "wx", 0o600);
  try {
    writeFileSync(fd, source, "utf8");
    linkSync(tmp, dest);
  } catch (error) {
    if (!alreadyExists(error) || readFile(dest) !== source) {
      throw Error("Could not save this Brief. Check for a conflict or a read-only folder.", { cause: error });
    }
  } finally {
    closeSync(fd);
    unlinkSync(tmp);
  }
}
