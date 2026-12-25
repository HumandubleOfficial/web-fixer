// WebHID inside real Firefox, with whatever devices are connected. Sends no reports.
// Run: cargo build && node tests/hid.e2e.mjs
import { createServer } from "node:http";
import assert from "node:assert/strict";
import { firefox, until, sleep } from "./firefox.mjs";

const server = createServer((_, res) => res.setHeader("content-type", "text/html").end(`<!doctype html>
<button id=b>connect</button><script>
window.early = "hid" in navigator && typeof navigator.hid === "object";
b.onclick = async () => { try { window.got = await navigator.hid.requestDevice({filters: []}); } catch (e) { window.err = e.name; } };
</script>`)).listen(0);
const site = `http://localhost:${server.address().port}/`;
const f = await firefox({ sites: { localhost: { hid: true } } });
const picker = () => until("picker", async () => (await f.contexts()).find(c => c.url.includes("picker.html"))?.context);
try {
  await f.go(site);
  assert.equal(await f.run("return early"), true, "ready before the page's own scripts");
  assert.deepEqual(await f.run("return (await navigator.hid.getDevices()).length"), 0);
  assert.equal(await f.run("try { await navigator.hid.requestDevice({filters: []}) } catch (e) { return e.name }"), "SecurityError", "needs a click");
  assert.equal(await f.run("try { await navigator.hid.requestDevice({filters: [{}]}) } catch (e) { return e.name }"), "TypeError");
  assert.equal(await f.run("try { new HIDDevice() } catch (e) { return e.name }"), "TypeError");

  await f.click("#b");
  let p = await picker();
  await until("device list", () => f.run("return document.querySelectorAll('input').length", p));
  if (process.argv[2]) await f.shot(process.argv[2], p);
  await f.click("#cancel", p);
  assert.equal(await until("cancel", () => f.run("return window.got && 'n' + got.length")), "n0");

  await f.click("#b");
  p = await picker();
  await until("device list", () => f.run("return document.querySelectorAll('input').length", p));
  await f.click("input", p);
  await f.click("#connect", p);
  const n = await until("grant", () => f.run("return got.length"));
  console.log(n, "interface(s):", await f.run("return got[0].productName"));
  assert.equal(await f.run("const d = got[0]; await d.open(); const o = d.opened; await d.close(); return [o, d.opened].join()"), "true,false");
  assert.equal(await f.run("await got[0].open(); try { await got[0].open() } catch (e) { return e.name }"), "InvalidStateError");

  await f.go(site);
  assert.equal(await f.run("return (await navigator.hid.getDevices()).length"), n, "remembered after reload");
  await f.run("await (await navigator.hid.getDevices())[0].open()");
  f.setState({ ...f.state(), grants: [] });
  await sleep(2000);
  assert.equal(await f.run("return (await navigator.hid.getDevices()).length"), 0, "removing access in the app works at once");

  f.setState({ sites: {}, grants: [] });
  await sleep(2000);
  await f.go(site);
  assert.equal(await f.run("return 'hid' in navigator"), false, "sites that are off are untouched");
  console.log("PASS");
} finally {
  if (f.logs.length) console.log(f.logs.slice(-15).join("\n"));
  await f.close();
  server.close();
}
