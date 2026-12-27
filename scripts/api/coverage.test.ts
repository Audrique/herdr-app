import { checkKitchenSinkCoverage, checkKitchenSinkCoverageSource } from "./coverage";
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { loadRepoApi } from "./compatibility";

const { currentKit, currentHerdr } = loadRepoApi();

/**
 * Explicit allowlist for symbols intentionally not exercised in the headless
 * kitchen-sink fixture (`tests/fixtures/kitchen-sink/main.js`). Every entry
 * must exist in the API baseline (stale entries fail CI).
 */
const KITCHEN_SINK_ALLOWLIST = new Map<string, string>([
  // GPUI's headless TestWindow leaves these two OS window manager actions unimplemented!().
  ["gpui-kit::Window.minimize_window", "unimplemented in GPUI TestWindow; needs a real OS window"],
  ["gpui-kit::Window.zoom_window", "unimplemented in GPUI TestWindow; needs a real OS window"],
  // Named slot for custom host-registered components; no built-in component declares a footer slot.
  ["gpui-kit::NativeElement.footer", "slot for custom registered components; no built-in component accepts footer"],
  // Process spawning/termination and external I/O covered by dedicated herdr-shell test suites.
  ["process::run", "spawns a real child process; covered by herdr-shell process tests"],
  ["process::exit", "requests host process termination"],
  ["net::connect", "opens a real TCP socket; covered by herdr-shell network tests"],
  ["net::default", "default export wrapping net.connect; covered by herdr-shell network tests"],
  ["net::Socket.read", "TCP socket instance method; covered by herdr-shell network tests"],
  ["net::Socket.write", "TCP socket instance method; covered by herdr-shell network tests"],
  ["net::Socket.close", "TCP socket instance method; covered by herdr-shell network tests"],
  ["websocket::WebSocket", "opens a real WebSocket; covered by herdr-shell network tests"],
  ["websocket::WebSocket.connect", "opens a real WebSocket; covered by herdr-shell network tests"],
  ["websocket::WebSocketSocket.read", "WebSocket instance method; covered by herdr-shell network tests"],
  ["websocket::WebSocketSocket.write", "WebSocket instance method; covered by herdr-shell network tests"],
  ["websocket::WebSocketSocket.close", "WebSocket instance method; covered by herdr-shell network tests"],
  ["global::fetch", "performs a real HTTP request; covered by herdr-shell http_request tests"],
  ["global::ShellFetchResponse.status", "fetch response property; covered by herdr-shell http_request tests"],
  ["global::ShellFetchResponse.ok", "fetch response property; covered by herdr-shell http_request tests"],
  ["global::ShellFetchResponse.url", "fetch response property; covered by herdr-shell http_request tests"],
  ["global::ShellFetchResponse.text", "fetch response method; covered by herdr-shell http_request tests"],
  ["global::ShellFetchResponse.json", "fetch response method; covered by herdr-shell http_request tests"],
  ["fs/promises::readFile", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::writeFile", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::readdir", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::exists", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::unlink", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::rmdir", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::mkdir", "touches the filesystem; covered by herdr-shell fs tests"],
  ["fs/promises::Dirent.name", "readdir({ withFileTypes: true }) entry; covered by herdr-shell fs tests"],
  ["fs/promises::Dirent.isDirectory", "readdir({ withFileTypes: true }) entry; covered by herdr-shell fs tests"],
]);

describe("kitchen-sink API coverage guard (TypeScript receiver-accurate)", () => {
  const fixturePath = "tests/fixtures/kitchen-sink/main.js";

  test("kitchen-sink fixture type-checks and covers the entire API baseline", () => {
    const report = checkKitchenSinkCoverage(currentKit, currentHerdr, fixturePath, KITCHEN_SINK_ALLOWLIST);
    if (report.typeErrors.length > 0) {
      throw new Error(`TypeScript errors in ${fixturePath}:\n  - ${report.typeErrors.join("\n  - ")}`);
    }
    if (report.staleAllowlist.length > 0) {
      throw new Error(`Stale entries in KITCHEN_SINK_ALLOWLIST:\n  - ${report.staleAllowlist.join("\n  - ")}`);
    }
    if (report.uncovered.length > 0) {
      throw new Error(
        `API baseline symbols not exercised by ${fixturePath} (${report.uncovered.length} missing):\n` +
          `  - ${report.uncovered.join("\n  - ")}\n\n` +
          `Exercise each new API in ${fixturePath} or add an explained entry to KITCHEN_SINK_ALLOWLIST.`,
      );
    }
    expect(report.total).toBeGreaterThan(500);
    expect(report.uncovered).toEqual([]);
  }, 600_000);

  test("enforces receiver identity (a call on one interface cannot satisfy another)", () => {
    const source = readFileSync(fixturePath, "utf8");
    const mutated = source
      .replace("    this.input.tokens();\n", "")
      .replace("    this.dock.release();\n", "")
      .replace("    repeatingTimer.cancel();\n", "")
      .replace("    this.asyncTask.cancel();\n", "    void this.asyncTask.cancel;\n");
    expect(mutated).not.toBe(source);

    const report = checkKitchenSinkCoverageSource(currentKit, currentHerdr, mutated, KITCHEN_SINK_ALLOWLIST);
    expect(report.uncovered).toContain("gpui-base::InputState.tokens");
    expect(report.uncovered).toContain("gpui-base::DockArea.release");
    expect(report.uncovered).toContain("gpui-kit::Task.cancel");
  }, 600_000);

  test("automatically catches new herdr functions, non-style NativeElement methods, interfaces, default exports, object type aliases, and View methods", () => {
    const source = readFileSync(fixturePath, "utf8");
    const extraHerdr = `${currentHerdr}\nexport function experimentalPing(): boolean;\n`;
    const extraKit = `${currentKit
      .replace(
        "    // Style methods that take an argument.",
        "    experimental_slot<Self extends Element>(this: Self): Self;\n\n    // Style methods that take an argument.",
      )
      .replace(
        'declare module "gpui-base" {',
        'declare module "gpui-base" {\n  export interface ExperimentalState { ping(): void; }\n  export type AliasState = { pong(): void };',
      )
      .replace(
        "    abstract render(cx: Context): Element | Entity | string;",
        "    abstract render(cx: Context): Element | Entity | string;\n    experimental(): void;",
      )}\ndeclare module "newmodule" {\n  export default function ping(): void;\n}\n`;
    const report = checkKitchenSinkCoverageSource(extraKit, extraHerdr, source, KITCHEN_SINK_ALLOWLIST);
    expect(report.uncovered).toContain("herdr::experimentalPing");
    expect(report.uncovered).toContain("gpui-kit::NativeElement.experimental_slot");
    expect(report.uncovered).toContain("gpui-base::ExperimentalState.ping");
    expect(report.uncovered).toContain("gpui-base::AliasState.pong");
    expect(report.uncovered).toContain("gpui-kit::View.experimental");
    expect(report.uncovered).toContain("newmodule::default");
  }, 600_000);
});
