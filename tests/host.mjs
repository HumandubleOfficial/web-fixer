// Talks to the real host the way Firefox does. Only lists, opens and closes devices; sends no reports.
// Run: cargo build && node tests/host.mjs
import { spawn } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import assert from "node:assert/strict";

const appdata = mkdtempSync(join(tmpdir(), "webfixer-"));
mkdirSync(join(appdata, "WebFixer"));
writeFileSync(join(appdata, "WebFixer", "state.json"), JSON.stringify({ sites: { "ok.test": { hid: true } } }));
const host = spawn("target/debug/webfixer.exe", ["manifest.json", "helper@webfixer.local"], {
  env: { ...process.env, APPDATA: appdata }, stdio: ["pipe", "pipe", "inherit"],
});

let buf = Buffer.alloc(0), next = 1;
const waiting = new Map(), events = [];
host.stdout.on("data", d => {
  buf = Buffer.concat([buf, d]);
  while (buf.length >= 4 && buf.length >= 4 + buf.readUInt32LE()) {
    const n = buf.readUInt32LE(), m = JSON.parse(buf.subarray(4, 4 + n));
    buf = buf.subarray(4 + n);
    if (m.id) waiting.get(m.id)(m); else events.push(m);
  }
});
const call = msg => new Promise(done => {
  const id = next++, body = Buffer.from(JSON.stringify({ id, ...msg })), len = Buffer.alloc(4);
  len.writeUInt32LE(body.length);
  waiting.set(id, done);
  host.stdin.write(Buffer.concat([len, body]));
});

try {
  await call({ session: 1, cmd: "hello", origin: "https://ok.test" });
  await call({ session: 2, cmd: "hello", origin: "https://other.test" });
  assert.equal((await call({ session: 2, cmd: "candidates", filters: [] })).error, "SecurityError", "site not turned on");
  assert.deepEqual((await call({ session: 1, cmd: "list" })).ok, [], "nothing granted yet");

  const found = (await call({ session: 1, cmd: "candidates", filters: [] })).ok;
  console.table(found);
  assert.equal((await call({ session: 1, cmd: "candidates", filters: [{ usagePage: 1, usage: 6 }] })).ok.length, 0, "keyboards hidden");
  assert.equal((await call({ session: 1, cmd: "open", device: 1 })).error, "NotAllowedError", "no grant, no access");

  for (const f of found) {
    const got = (await call({ session: 1, cmd: "grant", key: f.key })).ok;
    for (const d of got) {
      const tops = d.collections.map(c => `${c.usagePage.toString(16)}:${c.usage.toString(16)} in${c.inputReports.length}/out${c.outputReports.length}/feat${c.featureReports.length}`);
      const opened = await call({ session: 1, cmd: "open", device: d.device });
      const closed = await call({ session: 1, cmd: "close", device: d.device });
      console.log(d.vendorId.toString(16), d.productId.toString(16), JSON.stringify(d.productName), "ids:" + d.usesReportIds, tops.join(", "), "| open", opened.error ?? "ok", "close", closed.error ?? "ok");
      assert(!d.collections.some(c => c.usagePage === 1 && [2, 6, 7, 0x80].includes(c.usage)), "blocked collection leaked");
      const forgot = await call({ session: 1, cmd: "forget", device: d.device });
      assert(!forgot.error || got.length > 1, forgot.error);
    }
  }
  assert.deepEqual((await call({ session: 1, cmd: "list" })).ok, [], "forget removes access");
  console.log("PASS", events.length, "events");
} finally {
  host.stdin.end();
  await new Promise(r => host.on("exit", r));
  rmSync(appdata, { recursive: true, force: true });
}
