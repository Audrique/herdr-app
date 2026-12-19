// Synthetic approval endpoint for the private --browser Desktop suite.
// Never forwards messages or connects to a real browser.
import { readFileSync, writeFileSync } from "node:fs";

const data = readFileSync("live.jpg").toString("base64");
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request, server) {
    if (new URL(request.url).pathname === "/devtools/browser" && server.upgrade(request)) return;
    return new Response(null, { status: 403 });
  },
  websocket: {
    close() {
      server.stop(true);
    },
    message(socket, message) {
      const { id, sessionId, method, params } = JSON.parse(String(message));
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
      } else {
        reply(method === "Page.captureScreenshot" ? { data } : {});
        if (method === "Page.navigate" && params.url === "https://site.test") {
          event("Page.frameNavigated", { frame: { id: "main", url: "https://site.test/inbox" } });
        }
        if (method === "Input.dispatchKeyEvent" && params.text === "j") writeFileSync("tab-input", "1");
      }
    },
  },
});
writeFileSync("DevToolsActivePort", `${server.port}\n/devtools/browser`);
