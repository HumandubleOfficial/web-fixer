const PAGE_COMMANDS = ["list", "open", "close", "forget", "send", "sendFeature", "getFeature"];

let host = null, hostError = "", lastId = 0, lastSession = 0;
let sites = {};
const seen = new Map();     // tab id -> what happened while its page loaded
const waiting = new Map();  // message id -> resolve
const sessions = new Map(); // session -> page port
const pickers = new Map();  // tab id -> { list, choose }

function connectHost() {
  host = browser.runtime.connectNative("webfixer");
  host.onMessage.addListener(m => {
    if (m.id) {
      waiting.get(m.id)?.(m);
      waiting.delete(m.id);
    } else if (m.event === "sites") {
      hostError = "";
      sites = m.sites;
      applySites();
    } else if (m.event === "check") {
      openAndCheck(m.url);
    } else if (m.event === "measure") {
      measure();
    } else {
      sessions.get(m.session)?.postMessage(m);
    }
  });
  host.onDisconnect.addListener(p => {
    hostError = p.error?.message ?? "The Xenon Web Fixer app stopped.";
    host = null;
    for (const done of waiting.values()) done({ error: "NetworkError" });
    waiting.clear();
    // Pages must reconnect: the app has forgotten their open devices.
    for (const port of sessions.values()) port.disconnect();
    sessions.clear();
    setTimeout(connectHost, 5000);
  });
}

const ask = msg => new Promise(resolve => {
  if (!host) return resolve({ error: "NetworkError" });
  waiting.set(++lastId, resolve);
  host.postMessage({ ...msg, id: lastId });
});

// Scripts are registered only for sites the user turned on. One change at a time.
let applying = Promise.resolve();
function applySites() {
  applying = applying.then(async () => {
    const scripts = [];
    const add = (id, host, file, world) => scripts.push({
      id: `${id}:${host}`, js: [file], world, runAt: "document_start",
      matches: host === "localhost" ? ["http://localhost/*", "https://localhost/*"] : [`https://${host}/*`],
    });
    for (const [host, s] of Object.entries(sites)) {
      if (s.chrome) add("chrome", host, "chrome-page.js", "MAIN");
      if (s.files) add("files", host, "files-page.js", "MAIN");
      if (s.scroll) {
        add("scroll", host);
        const last = scripts.at(-1);
        delete last.js;
        delete last.world;
        last.css = ["scroll.css"];
      }
      if (s.hid) {
        add("bridge", host, "bridge.js", "ISOLATED");
        add("hid", host, "hid-page.js", "MAIN");
      }
    }
    // Firefox remembers these across restarts. Leave them alone when nothing changed, so no page slips through a gap.
    const ids = list => list.map(s => s.id).sort().join();
    if (ids(await browser.scripting.getRegisteredContentScripts()) === ids(scripts)) return;
    await browser.scripting.unregisterContentScripts();
    if (scripts.length) await browser.scripting.registerContentScripts(scripts);
  }).catch(e => console.error("Could not apply site settings", e));
}

browser.runtime.onConnect.addListener(async port => {
  const { sender } = port;
  if (port.name !== "hid" || sender.frameId !== 0 || !sender.tab || !host) return port.disconnect();

  const session = ++lastSession;
  sessions.set(session, port);
  port.onDisconnect.addListener(() => {
    sessions.delete(session);
    if (host) ask({ session, cmd: "end" });
  });
  // The origin comes from Firefox, never from the page.
  ask({ session, cmd: "hello", origin: new URL(sender.url).origin });

  port.onMessage.addListener(async m => {
    let reply;
    if (m.cmd === "request") {
      reply = await requestDevice(session, sender, m);
    } else if (PAGE_COMMANDS.includes(m.cmd)) {
      const { cmd, device, reportId, data } = m;
      reply = await ask({ session, cmd, device, reportId, data });
    } else {
      reply = { error: "TypeError" };
    }
    if (sessions.has(session)) port.postMessage({ id: m.id, ok: reply.ok, error: reply.error });
  });
});

async function requestDevice(session, sender, { filters, exclusionFilters }) {
  const tab = sender.tab.id;
  if (pickers.has(tab)) return { error: "InvalidStateError" };
  pickers.set(tab, null);
  try {
    const list = () => ask({ session, cmd: "candidates", filters, exclusionFilters });
    const first = await list();
    if (first.error) return first;
    const key = await new Promise((resolve, reject) => {
      pickers.set(tab, { list, choose: resolve, host: new URL(sender.url).host });
      browser.windows.create({ type: "popup", url: `picker.html?${tab}`, width: 460, height: 420 }).then(w => {
        const closed = id => {
          if (id !== w.id) return;
          browser.windows.onRemoved.removeListener(closed);
          resolve(null);
        };
        browser.windows.onRemoved.addListener(closed);
      }, reject);
    });
    return key ? await ask({ session, cmd: "grant", key }) : { ok: [] };
  } finally {
    pickers.delete(tab);
  }
}

// Only our own picker window may use these messages.
browser.runtime.onMessage.addListener(async (m, sender) => {
  if (!sender.url?.startsWith(browser.runtime.getURL("picker.html"))) return;
  const p = pickers.get(m.tab);
  if (!p) return { gone: true };
  if ("choose" in m) p.choose(m.choose);
  else return { host: p.host, devices: (await p.list()).ok ?? [] };
});

// ---- Act as Chrome ----
const everything = { urls: ["https://*/*", "http://localhost/*"] };
const hostOf = url => { try { return new URL(url).hostname; } catch { return ""; } };
const chromeVersion = Number(/Firefox\/(\d+)/.exec(navigator.userAgent)[1]) - 2; // the two run about two versions apart
const chromeHeaders = {
  "user-agent": `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${chromeVersion}.0.0.0 Safari/537.36`,
  "sec-ch-ua": `"Google Chrome";v="${chromeVersion}", "Chromium";v="${chromeVersion}", "Not A(Brand";v="24"`,
  "sec-ch-ua-mobile": "?0",
  "sec-ch-ua-platform": '"Windows"',
};
browser.webRequest.onBeforeSendHeaders.addListener(d => {
  const top = d.type === "main_frame" ? d.url : d.frameAncestors?.at(-1)?.url ?? d.documentUrl;
  // Google's sign-in distrusts browsers that lie about themselves, so it always sees the real Firefox.
  if (!sites[hostOf(top)]?.chrome || hostOf(d.url) === "accounts.google.com") return;
  const kept = d.requestHeaders.filter(h => !(h.name.toLowerCase() in chromeHeaders));
  return { requestHeaders: [...kept, ...Object.entries(chromeHeaders).map(([name, value]) => ({ name, value }))] };
}, everything, ["blocking", "requestHeaders"]);

// ---- Check a page ----
browser.webRequest.onBeforeRequest.addListener(d => {
  seen.set(d.tabId, { tracking: new Set(), addon: new Set(), coop: false });
}, { ...everything, types: ["main_frame"] });
browser.webRequest.onHeadersReceived.addListener(d => {
  const coop = d.responseHeaders.find(h => h.name.toLowerCase() === "cross-origin-opener-policy")?.value;
  const s = seen.get(d.tabId);
  if (s) s.coop = coop?.trim() === "same-origin";
}, { ...everything, types: ["main_frame"] }, ["responseHeaders"]);
browser.webRequest.onErrorOccurred.addListener(d => {
  const s = seen.get(d.tabId);
  if (!s) return;
  if (/^NS_ERROR_\w*TRACKING_URI$/.test(d.error)) s.tracking.add(hostOf(d.url));
  else if (d.error === "NS_ERROR_ABORT") s.addon.add(hostOf(d.url));
}, { ...everything, types: ["script", "sub_frame", "stylesheet", "xmlhttprequest", "image", "media"] });
browser.tabs.onRemoved.addListener(id => seen.delete(id));

// Runs in the page, isolated from it.
function look() {
  const text = document.body?.innerText.slice(0, 200000) ?? "";
  const locked = [document.documentElement, document.body].some(e => e && getComputedStyle(e).overflowY === "hidden");
  const tall = Math.max(document.documentElement.scrollHeight, document.body?.scrollHeight ?? 0);
  return {
    inline: [...document.scripts].filter(s => !s.src).map(s => s.textContent).join("\n").slice(0, 2e6),
    // Includes scripts loaded later by other scripts.
    scripts: [...new Set([...[...document.scripts].map(s => s.src),
      ...performance.getEntriesByType("resource").map(r => r.name).filter(u => /\.m?js(\?|$)/.test(u))])].filter(Boolean),
    // Only filler words may stand between "use" and "Chrome", so articles that merely mention Chrome don't match.
    wantsChrome: /unsupported browser|browser (is )?(not |un)supported|\bworks? on [^.\n]{0,40}\b(in|with) (google )?chrome\b|\b(use|switch to|try|download|install|open (it |this page )?in|works? (best )?(in|with)|supported (in|on|by))\s+((a|an|the|another|different|supported|compatible|modern|desktop|latest|newest|recent|versions? of|browser|browsers|like|such|as|either|google|microsoft|edge|safari|opera|or|and)[\s,:]+){0,9}chrome\b/i.exec(text)?.[0].replace(/\s+/g, " ") ?? "",
    google: !!document.querySelector('script[src*="accounts.google.com/gsi"], iframe[src*="accounts.google.com"], a[href*="accounts.google.com/o/oauth2"]'),
    scrollLocked: locked && tall > innerHeight + 100,
  };
}

async function check(tab) {
  const findings = [];
  const add = (kind, detail = "") => findings.push({ kind, detail });
  const [{ result: page }] = await browser.scripting.executeScript({ target: { tabId: tab.id }, func: look });
  const net = seen.get(tab.id);

  let code = page.inline, unread = Math.max(0, page.scripts.length - 80);
  await Promise.all(page.scripts.slice(0, 80).map(async url => {
    try {
      const r = await fetch(url, { cache: "force-cache", credentials: "omit", signal: AbortSignal.timeout(8000) });
      if (!r.ok) throw 0;
      code += "\n" + (await r.text()).slice(0, 5e6);
    } catch { unread++; }
  }));

  if (/navigator\.hid\b|["']hid["']\s*in\s*navigator/.test(code)) add("webhid");
  if (/navigator\.usb\b|["']usb["']\s*in\s*navigator/.test(code)) add("webusb");
  if (/navigator\.bluetooth\b|["']bluetooth["']\s*in\s*navigator/.test(code)) add("bluetooth");
  if (/\bshow(OpenFile|SaveFile|Directory)Picker\b/.test(code)) add("files");
  if (page.wantsChrome) add("chrome", page.wantsChrome);
  if (page.scrollLocked) add("scroll");
  if (net?.tracking.size) add("tracking", [...net.tracking].slice(0, 6).join(", "));
  if (net?.addon.size) add("addon", [...net.addon].slice(0, 6).join(", "));
  if (page.google) add(net?.coop ? "google-coop" : "google");
  if (unread) add("unread", String(unread));

  const { origin, pathname } = new URL(tab.url); // no query: it may hold private data
  await ask({ cmd: "report", url: origin + pathname, findings });
}

const loaded = id => new Promise(done => {
  const stop = () => { clearTimeout(timer); browser.tabs.onUpdated.removeListener(on); done(); };
  const on = (tab, change) => { if (tab === id && change.status === "complete") stop(); };
  const timer = setTimeout(stop, 30000);
  browser.tabs.onUpdated.addListener(on);
});

async function openAndCheck(url) {
  if (!/^(https:\/\/|http:\/\/localhost[:/])/.test(url)) return;
  const tab = await browser.tabs.create({ url });
  try {
    await loaded(tab.id);
    // Many sites load their real code after the page is "complete". Wait until nothing new has arrived for 2.5 seconds.
    for (let before = -1, i = 0; i < 6; i++) {
      const [{ result }] = await browser.scripting.executeScript({ target: { tabId: tab.id }, func: () => performance.getEntriesByType("resource").length });
      if (result === before) break;
      before = result;
      await new Promise(r => setTimeout(r, 2500));
    }
    await check(await browser.tabs.get(tab.id));
  } catch (e) {
    await ask({ cmd: "report", url, findings: [{ kind: "failed", detail: String(e.message ?? e) }] });
  }
}

browser.browserAction.onClicked.addListener(async tab => {
  const badge = text => browser.browserAction.setBadgeText({ text, tabId: tab.id });
  if (!host) {
    badge("!");
    browser.browserAction.setTitle({ tabId: tab.id, title: `The Xenon Web Fixer app isn't answering. Open it once, then try again. ${hostError}` });
    return;
  }
  badge("\u2026");
  try { await check(tab); badge(""); } catch { badge("n/a"); } // for example about: pages
});

// ---- Measure ----
async function measure() {
  const results = {};
  for (const url of ["https://en.wikipedia.org/wiki/Firefox", "https://developer.mozilla.org/en-US/docs/Web", "https://www.mozilla.org/en-US/"]) {
    const tab = await browser.tabs.create({ url, active: false });
    await loaded(tab.id);
    const times = [];
    for (let i = 0; i < 3; i++) {
      const done = loaded(tab.id);
      await browser.tabs.reload(tab.id, { bypassCache: true });
      await done;
      try {
        const [{ result }] = await browser.scripting.executeScript({ target: { tabId: tab.id }, func: () => performance.getEntriesByType("navigation")[0].duration });
        if (result > 0) times.push(result);
      } catch { /* the page failed to load */ }
    }
    await browser.tabs.remove(tab.id);
    if (times.length) results[hostOf(url)] = Math.round(times.sort((a, b) => a - b)[times.length >> 1]);
  }
  await ask({ cmd: "measured", results });
}

connectHost();
