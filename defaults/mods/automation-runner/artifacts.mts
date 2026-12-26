import type { JsonObject } from "../../shared/json.js";
// The same helper runs under Node or Bun. The background Core terminal owns
// the agent and its final write, even if Desktop closes during a long task.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { dirname, join, resolve } from "node:path";
import type { Plan, Request, RunInfo } from "../../types/artifacts.js";
import { fromAnswer, instructions, MAX_BYTES, validId } from "./brief.mjs";
import { checkout, detail, list, location, prepare, publish } from "./repository.mjs";

function record(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function runInfo(value: unknown): value is RunInfo {
  return (
    record(value) &&
    validId(value.taskId) &&
    validId(value.id) &&
    typeof value.task === "string" &&
    typeof value.started === "number" &&
    Number.isSafeInteger(value.started)
  );
}

function request(value: unknown): value is Request {
  if (!record(value)) {
    return false;
  }
  switch (value.action) {
    case "list":
      return (value.taskId === undefined || validId(value.taskId)) && typeof value.offset === "number";
    case "read":
      return typeof value.path === "string";
    case "prepare":
      return runInfo(value.run);
    default:
      return false;
  }
}

function plan(value: unknown): value is Plan {
  if (!record(value) || typeof value.root !== "string" || !runInfo(value.run)) {
    return false;
  }
  const prior = value.previous;
  return prior === undefined || (record(prior) && validId(prior.id) && typeof prior.path === "string");
}

function query(request: Request) {
  // This helper is installed at <appHome>/mods/automation-runner/artifacts.mjs.
  const root = checkout(location(resolve(dirname(process.argv[1]), "../..")));
  switch (request.action) {
    case "list":
      return list(root, request.taskId, request.offset);
    case "read":
      return detail(root, request.path);
    case "prepare": {
      const { run } = request;
      const previous = prepare(root, run);
      return {
        runtime: process.execPath,
        root,
        previous,
        instructions: instructions(run.id, !!previous),
      };
    }
  }
}

async function runAgent({ root, run, previous }: Plan, [program, ...args]: Array<string>) {
  // Do not feed a report to the shell or replay it as instructions. Only the
  // same task's verified previous file is available by reference.
  const env = { ...process.env };
  delete env.HERDR_PREVIOUS_BRIEF;
  if (checkout(root) !== root) {
    throw Error("The agent-artifacts checkout changed. Run again.");
  }
  if (previous) {
    const prior = detail(root, previous.path);
    if (prior.id !== previous.id || prior.taskId !== run.taskId) {
      throw Error("Previous Brief changed. Run again.");
    }
    env.HERDR_PREVIOUS_BRIEF = join(root, prior.path);
  }
  const child = spawn(program, args, { shell: false, stdio: ["inherit", "pipe", "inherit"], env });
  let tail = Buffer.alloc(0);
  child.stdout.on("data", (chunk: Buffer) => {
    // Keep Core output live. Hold only a bounded tail in memory and never
    // persist a temporary transcript, including on failure.
    if (!process.stdout.write(chunk)) {
      child.stdout.pause();
      process.stdout.once("drain", () => child.stdout.resume());
    }
    tail = Buffer.concat([tail, chunk]).subarray(-(MAX_BYTES + 1024));
  });
  const code: unknown = (await once(child, "close"))[0];
  if (code !== 0) {
    process.exitCode = typeof code === "number" ? code : 1;
    return;
  }
  const source = fromAnswer(tail.toString("utf8"), run, previous?.id);
  publish(root, run, source);
}

const [mode, payload, ...args] = process.argv.slice(2);
try {
  const data: unknown = JSON.parse(payload);
  if (mode === "run" && plan(data) && args[0]) {
    await runAgent(data, args);
  } else if (mode === "query" && request(data)) {
    process.stdout.write(JSON.stringify(query(data)));
  } else {
    throw Error("Invalid artifact operation.");
  }
} catch (error) {
  console.error(error instanceof Error ? error.message : "Could not access scheduled Briefs.");
  process.exitCode = 78;
}
