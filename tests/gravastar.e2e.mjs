// The live Gravastar page with a real keyboard plugged in. Connects and reads; changes nothing.
// Run: cargo build && node tests/gravastar.e2e.mjs [screenshot folder]
import assert from "node:assert/strict";
import { firefox, until, sleep } from "./firefox.mjs";

const out = process.argv[2];
const f = await firefox({ sites: { "hub.gravastar1.com": { hid: true } } });
try {
  await f.send("browsingContext.setViewport", { context: f.page, viewport: { width: 1400, height: 850 } });
  await f.go("https://hub.gravastar1.com/gravastar/connect");
  await until("connect button", () => f.run("return !!document.querySelector('button')"));
  assert.equal(await f.run("return typeof navigator.hid"), "object");
  await f.click("button");
  const p = await until("picker", async () => (await f.contexts()).find(c => c.url.includes("picker.html"))?.context);
  await until("device list", () => f.run("return document.querySelectorAll('input').length", p));
  console.log("offered:", await f.run("return [...document.querySelectorAll('label')].map(l => l.textContent)", p));
  await f.click("input", p);
  await f.click("#connect", p);
  await sleep(9000);
  console.log("url:", await f.run("return location.href"));
  console.log("text:", (await f.run("return document.body.innerText")).replace(/\s+/g, " ").slice(0, 900));
  console.log("devices:", await f.run("return (await navigator.hid.getDevices()).map(d => [d.productName, d.opened, d.collections.map(c => c.usagePage.toString(16)).join()].join(' '))"));
  if (out) await f.shot(`${out}/gravastar.png`);
} catch (e) {
  if (out) await f.shot(`${out}/gravastar.png`).catch(() => {});
  throw e;
} finally {
  console.log(f.logs.slice(-15).join("\n"));
  await f.close();
}
