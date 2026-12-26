// Drive only the installed launcher's WebView on the disposable ARM runner.
import { setTimeout as delay } from "node:timers/promises";
if (process.env.RUNNER_ENVIRONMENT !== "github-hosted" || process.env.RUNNER_ARCH !== "ARM64") {
  throw new Error("Requires the hosted ARM64 installer test");
}

async function clickStart(url) {
  const socket = new WebSocket(url);
  try {
    return await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("WebView timeout")), 5000);
      socket.onopen = () => socket.send(JSON.stringify({
        id: 1, method: "Runtime.evaluate",
        params: { expression: `(() => {
          const button = [...document.querySelectorAll("button")].find(b => b.textContent.trim() === "启动");
          if (!button || button.disabled) return button ? "disabled" : document.readyState + ":" + document.querySelectorAll("button").length;
          button.click();
          return true;
        })()` },
      }));
      socket.onerror = () => { clearTimeout(timer); reject(new Error("Cannot reach WebView")); };
      socket.onmessage = ({ data }) => {
        const msg = JSON.parse(data);
        if (msg.id !== 1) return;
        clearTimeout(timer);
        resolve(msg.result?.result?.value ?? "no result");
      };
    });
  } finally {
    socket.close();
  }
}

let clicked = false;
let state;
for (let i = 0; i < 60; i++) {
  await delay(1000);
  if (!clicked) {
    const pages = await fetch("http://127.0.0.1:19222/json/list").then(r => r.json()).catch(() => []);
    const page = pages.find(p => p.type === "page" && /^https?:\/\/tauri\.localhost(\/|$)/.test(p.url));
    const result = page ? await clickStart(page.webSocketDebuggerUrl) : "waiting";
    const current = JSON.stringify([result, pages.map(p => [p.type, p.url.split(/[?#]/)[0].slice(0, 65)])]);
    if (current !== state) console.log("Launcher WebView", current);
    state = current;
    clicked = result === true;
  }
  if (clicked && await fetch("http://127.0.0.1:15173/api/health").then(r => r.ok).catch(() => false)) {
    process.exit(0);
  }
}
throw new Error(clicked ? "Service did not start" : "No enabled Start button in the launcher");
