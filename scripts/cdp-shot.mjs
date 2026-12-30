// Capture a PNG screenshot of the running RecluseDock WebView via CDP.
// Usage: node scripts/cdp-shot.mjs <output.png> [port]
import { writeFileSync } from "node:fs";

const out = process.argv[2] || "dock-shot.png";
const port = process.argv[3] || process.env.CDP_PORT || "9222";
const targets = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json());
const want = process.env.CDP_TARGET || "";
const pages = targets.filter((t) => t.type === "page");
const page =
  pages.find((t) => !want || t.title === want) ||
  pages.find((t) => (t.title || "").includes(want) || (t.url || "").includes(want));
if (!page) {
  console.error("no page target found");
  process.exit(2);
}
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve);
  ws.addEventListener("error", reject);
});
const result = await new Promise((resolve, reject) => {
  const timer = setTimeout(() => reject(new Error("CDP screenshot timeout")), 15000);
  ws.addEventListener("message", (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id !== 1) return;
    clearTimeout(timer);
    if (msg.error) reject(new Error(JSON.stringify(msg.error)));
    else resolve(msg.result);
  });
  ws.send(JSON.stringify({ id: 1, method: "Page.captureScreenshot", params: { format: "png", fromSurface: true } }));
});
writeFileSync(out, Buffer.from(result.data, "base64"));
console.log(`saved ${out}`);
ws.close();
