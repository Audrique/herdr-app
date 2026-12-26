import { isObject, parseJson } from "../../../defaults/shared/json";
import assert from "node:assert/strict";
// Synthetic approval endpoint for the private --browser Desktop suite.
// Never forwards messages or connects to a real browser.
import { readFileSync, writeFileSync } from "node:fs";

const data = readFileSync("live.jpg").toString("base64");
const unavailableOnce = new Set(["Page.captureScreenshot", "Page.getNavigationHistory"]);
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request, server) {
    if (new URL(request.url).pathname === "/devtools/browser" && server.upgrade(request)) {
      return;
    }
    return new Response(null, { status: 403 });
  },
  websocket: {
    async close() {
      await server.stop(true);
    },
    message(socket, message) {
      const request = parseJson(String(message));
      assert(isObject(request), "malformed CDP request");
      const { id, sessionId, method, params } = request;
      assert(typeof id === "number" && typeof method === "string" && isObject(params), "invalid CDP method");
      assert(sessionId === undefined || typeof sessionId === "string");
      const reply = (result = {}) => socket.send(JSON.stringify({ id, result }));
      const event = (method: string, params: object) => socket.send(JSON.stringify({ sessionId, method, params }));
      if (method === "Target.createTarget" && !sessionId && params.url === "about:blank") {
        event("Target.targetCreated", { targetInfo: { targetId: "unrelated", type: "page" } });
        reply({ targetId: "owned" });
      } else if (method === "Target.attachToTarget" && params.targetId === "owned") {
        reply({ sessionId: "new-tab" });
      } else if (method === "Target.closeTarget" && params.targetId === "owned") {
        reply();
        writeFileSync("tab-closed", "1");
      } else if (sessionId !== "new-tab" || !/^(Page|Input|Emulation)\./.test(method)) {
        writeFileSync("unexpected-command", method);
        socket.close();
      } else if (unavailableOnce.delete(method)) {
        const error = { code: -32_000, message: "Not attached to an active page" };
        socket.send(JSON.stringify({ id, error }));
        if (method === "Page.captureScreenshot") {
          event("Page.loadEventFired", {});
        }
      } else if (method === "Page.getNavigationHistory") {
        reply({
          currentIndex: 1,
          entries: [
            { id: 1, url: "https://site.test/start" },
            { id: 2, url: "https://site.test/inbox" },
          ],
        });
      } else if (method === "Page.navigateToHistoryEntry") {
        if (params.entryId === 1) {
          writeFileSync("went-back", "1", { flag: "wx" });
        }
        reply();
      } else {
        reply(method === "Page.captureScreenshot" ? { data } : {});
        if (method === "Page.navigate" && params.url === "https://site.test") {
          event("Page.frameNavigated", { frame: { id: "main", url: "https://site.test/inbox" } });
        }
        if (method === "Input.dispatchKeyEvent" && params.text === "j") {
          writeFileSync("tab-input", "1");
        }
      }
    },
  },
});
writeFileSync("DevToolsActivePort", `${server.port}\n/devtools/browser`);
