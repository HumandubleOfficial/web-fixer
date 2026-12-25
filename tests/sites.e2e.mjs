// Act as Chrome, restore scrolling, and the page check, in real Firefox.
// Run: cargo build && node tests/sites.e2e.mjs
import { createServer } from "node:http";
import assert from "node:assert/strict";
import { firefox, until, sleep } from "./firefox.mjs";

let agent, hints;
const server = createServer((q, r) => {
  if (q.url.startsWith("/app.js")) return r.end("if ('hid' in navigator) navigator.hid.getDevices(); if (window.showOpenFilePicker) showOpenFilePicker()");
  if (q.url === "/favicon.ico") return r.writeHead(404).end();
  agent = q.headers["user-agent"];
  hints = q.headers["sec-ch-ua"];
  r.setHeader("content-type", "text/html");
  if (q.url === "/clean") return r.end("<!doctype html><p>All good here.");
  r.setHeader("cross-origin-opener-policy", "same-origin");
  r.end(`<!doctype html><style>body{overflow:hidden}div{height:5000px}</style><div>Please use Google Chrome to continue.</div>
    <script src=/app.js></script><script src="https://accounts.google.com/gsi/client"></script><script src="https://static.criteo.net/js/ld/ld.js"></script>
    <script>window.ua = navigator.userAgent; window.isChrome = !!window.chrome && navigator.vendor === "Google Inc."</script>`);
}).listen(0);
const site = `http://localhost:${server.address().port}`;
const f = await firefox({ prefs: { "remote.prefs.recommended": false, "browser.contentblocking.category": "strict" } });
try {
  await f.go(site + "/");
  assert.match(agent, /Firefox/, "off by default");
  assert.equal(await f.run("return isChrome"), false);
  assert.equal(await f.run("return getComputedStyle(document.body).overflowY"), "hidden");

  const check = async (id, url) => {
    f.setState({ ...f.state(), request: { id, kind: "check", url } });
    return until("report", () => { const s = f.state(); return s.show && s.reports.localhost; }, 25000);
  };
  let r = await check(1, site + "/?private=1");
  console.log(r);
  const kinds = r.findings.map(x => x.kind);
  for (const k of ["webhid", "files", "chrome", "scroll", "tracking", "google-coop"]) assert(kinds.includes(k), "missed " + k);
  assert(!r.url.includes("private"), "the query is never stored");

  f.setState({ ...f.state(), show: null });
  r = await check(2, site + "/clean");
  assert.deepEqual(r.findings, [], "no false alarms on a clean page");

  f.setState({ sites: { localhost: { chrome: true, scroll: true } } });
  await sleep(2200);
  await f.go(site + "/");
  assert.match(agent, /Chrome\/\d+\.0\.0\.0 Safari/);
  assert.match(hints, /Google Chrome/);
  assert.equal(await f.run("return ua"), agent, "page and request agree");
  assert.equal(await f.run("return isChrome"), true);
  assert.notEqual(await f.run("return getComputedStyle(document.body).overflowY"), "hidden");
  assert.equal(await f.run("scrollTo(0, 900); return scrollY"), 900);
  console.log("PASS sites");
} finally {
  await f.close();
  server.close();
}
