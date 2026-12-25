// Drives a real Firefox in a throwaway profile. Shared by the end-to-end tests.
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

export const sleep = ms => new Promise(r => setTimeout(r, ms));

export async function until(what, check, ms = 15000) {
  for (const end = Date.now() + ms; ;) {
    const v = await check();
    if (v) return v;
    if (Date.now() > end) throw new Error("Timed out waiting for " + what);
    await sleep(150);
  }
}

export async function firefox({ sites = {}, grants = [], prefs = {}, headless = true, helper = true, reuse, browser = "C:/Program Files/Mozilla Firefox/firefox.exe" } = {}) {
  const root = reuse ?? mkdtempSync(join(tmpdir(), "webfixer-ff-"));
  const profile = join(root, "profile"), appdata = join(root, "appdata"), local = join(root, "local");
  for (const d of [profile, join(appdata, "WebFixer"), local]) mkdirSync(d, { recursive: true });
  const stateFile = join(appdata, "WebFixer", "state.json");
  const setState = s => writeFileSync(stateFile, JSON.stringify(s));
  if (!reuse) setState({ sites, grants });
  const all = { "browser.shell.checkDefaultBrowser": false, "datareporting.policy.dataSubmissionEnabled": false,
    "browser.aboutwelcome.enabled": false, "app.update.disabledForTesting": true, "toolkit.telemetry.enabled": false, ...prefs };
  if (!reuse) writeFileSync(join(profile, "user.js"), Object.entries(all).map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});`).join("\n"));

  // Registers a copy inside the throwaway folder. Put back afterwards if the app was installed for real.
  const env = { ...process.env, APPDATA: appdata, LOCALAPPDATA: local, WEBFIXER_NO_WINDOW: "1", MOZ_REMOTE_ALLOW_SYSTEM_ACCESS: "1" }; // lets tests reach the picker window
  const exe = resolve(process.env.WEBFIXER_EXE ?? "target/debug/webfixer.exe");
  if (helper) execFileSync(exe, ["--install"], { env });

  const ff = spawn(browser,
    ["-no-remote", "-profile", profile, "--remote-debugging-port", "0", ...(headless ? ["-headless"] : []), "about:blank"],
    { env, stdio: ["ignore", "ignore", "pipe"] });
  let log = "";
  ff.stderr.on("data", d => log += d);
  const url = await until("Firefox to start", () => /WebDriver BiDi listening on (ws:\S+)/.exec(log)?.[1], 40000);

  const ws = new WebSocket(url + "/session");
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  let id = 0;
  const waiting = new Map(), logs = [];
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (m.id) { waiting.get(m.id)(m); waiting.delete(m.id); }
    else if (m.method === "log.entryAdded") logs.push(`${m.params.level}: ${m.params.text}`);
  };
  const send = (method, params = {}) => new Promise((ok, no) => {
    waiting.set(++id, m => m.type === "error" ? no(new Error(`${method}: ${m.message}`)) : ok(m.result));
    ws.send(JSON.stringify({ id, method, params }));
  });
  await send("session.new", { capabilities: {} });
  await send("session.subscribe", { events: ["log.entryAdded"] });
  if (helper) await send("webExtension.install", { extensionData: { type: "path", path: resolve("helper") } });
  if (helper) await sleep(3000); // the helper starts the app and registers its scripts

  const contexts = async () => (await send("browsingContext.getTree")).contexts;
  const page = (await contexts())[0].context;
  const run = async (code, context = page, userActivation = false) => {
    const r = await send("script.evaluate", {
      expression: `(async () => JSON.stringify(await (async () => { ${code} })()))()`,
      target: { context }, awaitPromise: true, userActivation,
    });
    if (r.type === "exception") throw new Error(r.exceptionDetails.text);
    return r.result.value === undefined ? undefined : JSON.parse(r.result.value);
  };
  return {
    send, run, page, contexts, logs, setState, profile, root, appdata,
    state: () => JSON.parse(readFileSync(stateFile, "utf8")),
    go: url => send("browsingContext.navigate", { context: page, url, wait: "complete" }),
    click: async (selector, context = page) => {
      const p = await run(`const e = document.querySelector(${JSON.stringify(selector)}); e.scrollIntoView({block:"center"}); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]`, context);
      await send("input.performActions", { context, actions: [{ type: "pointer", id: "m", actions: [
        { type: "pointerMove", x: Math.round(p[0]), y: Math.round(p[1]) }, { type: "pointerDown", button: 0 }, { type: "pointerUp", button: 0 }] }] });
    },
    shot: async (file, context = page) => writeFileSync(file, Buffer.from((await send("browsingContext.captureScreenshot", { context })).data, "base64")),
    chrome: async code => run(code, (await send("browsingContext.getTree", { "moz:scope": "chrome" })).contexts[0].context),
    async close({ keep = false } = {}) {
      if (ff.exitCode !== null) return;
      await send("browser.close").catch(() => {});
      await Promise.race([new Promise(r => ff.on("exit", r)), sleep(8000)]);
      ff.kill();
      if (helper) execFileSync(exe, ["--uninstall"], { env });
      const installed = join(process.env.LOCALAPPDATA, "WebFixer", "webfixer.exe");
      try { execFileSync(installed, ["--install"]); } catch { /* not installed for real */ }
      await sleep(500);
      if (!keep) rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    },
  };
}
