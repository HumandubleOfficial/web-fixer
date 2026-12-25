// Measures the speed-tweak candidates against Firefox defaults. Run it alone: other work skews the numbers.
// Run: node tests/speed.mjs
import { createServer } from "node:http";
import { firefox, sleep } from "./firefox.mjs";

const groups = {
  default: {},
  connections: { "network.http.max-connections": 1800, "network.http.max-persistent-connections-per-server": 10 },
  buffers: { "network.buffer.cache.size": 65535, "network.buffer.cache.count": 48 },
  graphics: { "gfx.content.skia-font-cache-size": 20, "gfx.canvas.accelerated.cache-size": 512 },
};

// Many small files over HTTP/1.1 with 30 ms delay, plus one large download and a lot of text and canvas work.
const big = Buffer.alloc(24 << 20, 120);
const server = createServer((req, res) => {
  if (req.url === "/big") return res.end(big);
  if (req.url.startsWith("/a")) return setTimeout(() => res.setHeader("content-type", "text/css").end("a{}"), 30);
  res.setHeader("content-type", "text/html");
  if (req.url === "/files") return res.end("<!doctype html>" + Array.from({ length: 90 }, (_, i) => `<link rel=stylesheet href=/a${i}>`).join(""));
  res.end("<!doctype html><canvas id=c width=1200 height=800></canvas>");
}).listen(0);
const base = `http://localhost:${server.address().port}`;
const sites = ["https://en.wikipedia.org/wiki/Firefox", "https://developer.mozilla.org/en-US/docs/Web", "https://github.com/rust-lang/rust"];

const median = a => a.toSorted((x, y) => x - y)[a.length >> 1];
const results = {};
const note = (g, test, ms) => ((results[test] ??= {})[g] ??= []).push(ms);

// Two rounds in opposite order, so a slow moment doesn't always hit the same group.
for (const round of [Object.keys(groups), Object.keys(groups).reverse()]) for (const g of round) {
  const f = await firefox({ helper: false, prefs: { "remote.prefs.recommended": false, ...groups[g] } });
  try {
    await f.send("network.setCacheBehavior", { cacheBehavior: "bypass" });
    const load = async url => { await f.go(url); return f.run("const n = performance.getEntriesByType('navigation')[0]; return n.loadEventEnd || performance.now()"); };
    await load(base + "/files"); // warm up
    for (let i = 0; i < 4; i++) note(g, "90 small files (HTTP/1.1)", await load(base + "/files"));
    await load(base + "/");
    for (let i = 0; i < 4; i++) {
      note(g, "24 MB download", await f.run("const t = performance.now(); await (await fetch('/big')).arrayBuffer(); return performance.now() - t"));
      note(g, "text and canvas drawing", await f.run(`const x = c.getContext("2d"), t = performance.now();
        for (let i = 0; i < 6000; i++) { x.font = (8 + i % 60) + "px serif"; x.fillText("Speed " + i, i % 1100, i % 780); }
        x.getImageData(0, 0, 1, 1); return performance.now() - t`));
    }
    for (const s of sites) note(g, new URL(s).host, await load(s));
  } finally { await f.close(); }
}
server.close();
const table = {};
for (const [test, by] of Object.entries(results)) {
  const spread = Math.max(...by.default) - Math.min(...by.default);
  table[test] = { "normal variation": "±" + Math.round(spread / 2) };
  for (const g of Object.keys(groups)) table[test][g] = Math.round(median(by[g]));
}
console.table(table);
