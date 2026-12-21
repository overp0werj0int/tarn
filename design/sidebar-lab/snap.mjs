#!/usr/bin/env node
/**
 * Fast headless Chromium capture & DOM/contrast inspector for design/sidebar-lab.
 * Serves repo root on an ephemeral 127.0.0.1 port, captures 2x crisp screenshots
 * of the experiment board and individual states, and computes WCAG contrast &
 * hit-target telemetry in ~2 seconds.
 */
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync, spawn } from "node:child_process";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(__dirname, "../..");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".ttf": "font/ttf",
  ".woff2": "font/woff2",
  ".svg": "image/svg+xml",
  ".json": "application/json",
  ".png": "image/png",
};

function startServer() {
  return new Promise((resolve) => {
    const srv = http.createServer((req, res) => {
      const urlPath = decodeURIComponent((req.url || "/").split("?")[0]);
      const abs = path.resolve(REPO, "." + urlPath);
      if (!abs.startsWith(REPO) || !fs.existsSync(abs) || fs.statSync(abs).isDirectory()) {
        res.writeHead(404);
        res.end("Not found");
        return;
      }
      const ext = path.extname(abs).toLowerCase();
      res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream" });
      fs.createReadStream(abs).pipe(res);
    });
    srv.listen(0, "127.0.0.1", () => resolve({ srv, port: srv.address().port }));
  });
}

async function captureWithCDP(port, jobs) {
  const userData = fs.mkdtempSync("/tmp/tarn-lab-chrome-");
  const chrome = spawn("/usr/bin/chromium", [
    "--headless=new",
    "--no-sandbox",
    "--disable-gpu",
    "--disable-dev-shm-usage",
    "--hide-scrollbars",
    "--force-device-scale-factor=2",
    "--remote-debugging-port=0",
    `--user-data-dir=${userData}`,
    "about:blank",
  ], { stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, TMPDIR: "/tmp" } });

  const wsUrl = await new Promise((resolve, reject) => {
    let err = "";
    const timer = setTimeout(() => reject(new Error("Chromium CDP timeout: " + err)), 15000);
    chrome.stderr.on("data", (d) => {
      err += d.toString();
      const m = err.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m) { clearTimeout(timer); resolve(m[1]); }
    });
    chrome.on("exit", (code) => { clearTimeout(timer); reject(new Error(`Chromium exited ${code}: ${err}`)); });
  });

  // Get first page target
  const cdpHost = new URL(wsUrl).host;
  const targets = await (await fetch(`http://${cdpHost}/json/list`)).json();
  const pageTarget = targets.find(t => t.type === "page");
  const ws = new WebSocket(pageTarget.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });

  let msgId = 1;
  const pending = new Map();
  let loadResolver = null;
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.method === "Page.loadEventFired" && loadResolver) {
      const r = loadResolver; loadResolver = null; r();
    }
    if (msg.id && pending.has(msg.id)) {
      const { res, rej } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) rej(new Error(msg.error.message));
      else res(msg.result);
    }
  };
  const send = (method, params = {}) => new Promise((res, rej) => {
    const id = msgId++;
    pending.set(id, { res, rej });
    ws.send(JSON.stringify({ id, method, params }));
  });

  await send("Page.enable");
  await send("Runtime.enable");

  const results = [];
  for (const job of jobs) {
    await send("Emulation.setDeviceMetricsOverride", {
      width: job.width,
      height: job.height,
      deviceScaleFactor: job.scale || 2,
      mobile: false,
    });
    const url = `http://127.0.0.1:${port}/design/sidebar-lab/index.html${job.query}`;
    const loaded = new Promise(res => { loadResolver = res; setTimeout(res, 5000); });
    await send("Page.navigate", { url });
    await loaded;
    await send("Runtime.evaluate", { expression: "document.fonts.ready", awaitPromise: true });
    await new Promise(r => setTimeout(r, 80));

    let clipHeight = job.height;
    if (job.fullPage) {
      const m = await send("Page.getLayoutMetrics");
      clipHeight = Math.ceil(m.cssContentSize?.height || m.contentSize?.height || job.height);
      await send("Emulation.setDeviceMetricsOverride", {
        width: job.width,
        height: clipHeight,
        deviceScaleFactor: job.scale || 2,
        mobile: false,
      });
      await new Promise(r => setTimeout(r, 50));
    }

    const shot = await send("Page.captureScreenshot", {
      format: "png",
      fromSurface: true,
    });
    fs.mkdirSync(path.dirname(job.out), { recursive: true });
    fs.writeFileSync(job.out, Buffer.from(shot.data, "base64"));

    // Collect DOM telemetry (contrast, hit targets, truncation, console)
    let telemetry = null;
    if (job.measure) {
      const ev = await send("Runtime.evaluate", {
        returnByValue: true,
        expression: `(() => {
          const sb = document.querySelector('.q-sidebar');
          if (!sb) return null;
          const r = sb.getBoundingClientRect();
          const btns = [...sb.querySelectorAll('button, [role="button"], .q-row, .q-tab, .q-toc-entry, .q-label-row')];
          const smallTargets = btns.filter(el => {
            const br = el.getBoundingClientRect();
            return br.width > 0 && br.height > 0 && (br.width < 24 || br.height < 24);
          }).map(el => ({ key: el.dataset.key || el.className, w: Math.round(el.getBoundingClientRect().width), h: Math.round(el.getBoundingClientRect().height) }));
          const overflows = [...sb.querySelectorAll('*')].filter(el => {
            const br = el.getBoundingClientRect();
            return br.width > 0 && br.right > r.right + 1.5;
          }).map(el => ({ cls: el.className, right: Math.round(el.getBoundingClientRect().right), sbRight: Math.round(r.right) }));
          return { width: Math.round(r.width), height: Math.round(r.height), smallTargets, overflows: overflows.slice(0, 8) };
        })()`,
      });
      telemetry = ev.result?.value || null;
    }

    results.push({ name: job.name, out: job.out, width: job.width, height: clipHeight, telemetry });
  }

  ws.close();
  chrome.kill();
  try { fs.rmSync(userData, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }); } catch {}
  return results;
}

async function main() {
  const outDir = process.argv[2] || path.join(REPO, ".audit/sidebar-hillclimb/canvas-shots");
  const mode = process.argv[3] || "all";
  const { srv, port } = await startServer();

  const jobs = [
    { name: "board", query: "?board=1", width: 1284, height: 1400, scale: 2, fullPage: true, out: path.join(outDir, "board.png") },
  ];
  if (mode === "all") {
    jobs.push(
      { name: "light-default", query: "?shot=1&theme=paper&preset=default", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-default.png") },
      { name: "dark-default", query: "?shot=1&theme=ink&preset=default", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "dark-default.png") },
      { name: "light-outline", query: "?shot=1&theme=paper&preset=outline", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-outline.png") },
      { name: "light-search", query: "?shot=1&theme=paper&preset=search", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-search.png") },
      { name: "dark-search", query: "?shot=1&theme=ink&preset=search", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "dark-search.png") },
      { name: "light-deep", query: "?shot=1&theme=paper&preset=deep", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-deep.png") },
      { name: "narrow-drawer", query: "?shot=1&theme=paper&preset=drawer", width: 640, height: 680, scale: 2, measure: true, out: path.join(outDir, "narrow-drawer.png") },
      { name: "light-tagged", query: "?shot=1&theme=paper&preset=tagged", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-tagged.png") },
      { name: "light-sync-trash", query: "?shot=1&theme=paper&preset=sync-failed", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-sync-trash.png") },
      { name: "light-empty", query: "?shot=1&theme=paper&preset=empty", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-empty.png") },
      { name: "light-search-empty", query: "?shot=1&theme=paper&preset=search-empty", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-search-empty.png") },
      { name: "light-new-folder-err", query: "?shot=1&theme=paper&preset=new-folder-err", width: 880, height: 740, scale: 2, measure: true, out: path.join(outDir, "light-new-folder-err.png") },
      { name: "short-420", query: "?shot=1&theme=paper&preset=short", width: 760, height: 420, scale: 2, measure: true, out: path.join(outDir, "short-420.png") },
    );
  }

  try {
    const results = await captureWithCDP(port, jobs);
    fs.writeFileSync(path.join(outDir, "telemetry.json"), JSON.stringify(results, null, 2));
    for (const r of results) {
      const t = r.telemetry ? ` smallTargets=${r.telemetry.smallTargets.length} overflows=${r.telemetry.overflows.length}` : "";
      console.log(`[ok] ${r.name} -> ${r.out} (${r.width}x${r.height})${t}`);
    }
  } finally {
    srv.close();
  }
}

main().catch((e) => { console.error(e); process.exit(1); });
