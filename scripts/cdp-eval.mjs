// Evaluate a JS expression inside the running RecluseDock WebView2 page.
// Usage: node scripts/cdp-eval.mjs "<expression>" [port]
// The WebView2 remote debugging endpoint is enabled with
// WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
const port = process.argv[3] || process.env.CDP_PORT || "9222";
const expression = process.argv[2];
if (!expression) {
  console.error("usage: node scripts/cdp-eval.mjs <expression> [port]");
  process.exit(2);
}

const targets = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json());
const want = process.env.CDP_TARGET || "";
const pages = targets.filter((t) => t.type === "page");
const page =
  pages.find((t) => !want || t.title === want) ||
  pages.find((t) => (t.title || "").includes(want) || (t.url || "").includes(want));
if (!page || !page.webSocketDebuggerUrl) {
  console.error("no page target found:", JSON.stringify(targets));
  process.exit(3);
}

const ws = new WebSocket(page.webSocketDebuggerUrl);
const timeout = setTimeout(() => {
  console.error("CDP timeout");
  process.exit(4);
}, 20000);

ws.addEventListener("open", () => {
  ws.send(
    JSON.stringify({
      id: 1,
      method: "Runtime.evaluate",
      params: {
        expression,
        returnByValue: true,
        awaitPromise: true,
        userGesture: true,
      },
    })
  );
});

ws.addEventListener("message", (ev) => {
  let msg;
  try {
    msg = JSON.parse(ev.data);
  } catch {
    return;
  }
  if (msg.id !== 1) return;
  clearTimeout(timeout);
  if (msg.error) {
    console.error(JSON.stringify(msg.error));
    process.exit(5);
  }
  const res = msg.result || {};
  if (res.exceptionDetails) {
    console.error(JSON.stringify(res.exceptionDetails, null, 2));
    process.exit(6);
  }
  const value = res.result ? res.result.value : undefined;
  if (typeof value === "string") console.log(value);
  else console.log(JSON.stringify(value, null, 2));
  ws.close();
});

ws.addEventListener("error", (err) => {
  console.error("websocket error:", err.message || err);
  process.exit(7);
});
