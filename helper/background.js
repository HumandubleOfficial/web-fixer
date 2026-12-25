const PAGE_COMMANDS = ["list", "open", "close", "forget", "send", "sendFeature", "getFeature"];

let host = null, hostError = "", lastId = 0, lastSession = 0;
let sites = {};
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
    } else {
      sessions.get(m.session)?.postMessage(m);
    }
  });
  host.onDisconnect.addListener(p => {
    hostError = p.error?.message ?? "The Web Fixer app stopped.";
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
      if (s.hid) {
        add("bridge", host, "bridge.js", "ISOLATED");
        add("hid", host, "hid-page.js", "MAIN");
      }
    }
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

connectHost();
