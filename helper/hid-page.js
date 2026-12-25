// Runs inside the page itself. Provides navigator.hid (https://wicg.github.io/webhid/).
// Everything here can be read or changed by the page, so nothing here is trusted.
(() => {
  if ("hid" in navigator || !window.isSecureContext) return;

  let port, last = 0;
  const waiting = new Map(), devices = new Map();
  const make = Symbol(); // stops pages constructing HID or HIDDevice themselves

  const connect = () => {
    const channel = new MessageChannel();
    port = channel.port1;
    port.onmessage = e => onMessage(e.data);
    window.postMessage("webfixer-hid", "*", [channel.port2]);
  };
  // Whichever of the two scripts loads second completes the handshake.
  document.addEventListener("webfixer-hid-ready", connect, { once: true });
  connect();

  const call = (cmd, args = {}) => new Promise((resolve, reject) => {
    waiting.set(++last, { resolve, reject });
    port.postMessage({ id: last, cmd, ...args });
  });

  const fail = name => name === "TypeError"
    ? new TypeError("Invalid WebHID argument")
    : new DOMException({
        NotAllowedError: "Access to this device or report is not allowed.",
        SecurityError: "Must be handling a user gesture to show a permission request.",
        InvalidStateError: "The device is not in the right state for this operation.",
      }[name] ?? "The device operation failed.", name);

  function onMessage(m) {
    if (m.id) {
      const w = waiting.get(m.id);
      waiting.delete(m.id);
      if (w) m.error ? w.reject(fail(m.error)) : w.resolve(m.ok);
    } else if (m.event === "input") {
      const d = devices.get(m.device);
      if (d?.opened) {
        const data = new DataView(Uint8Array.fromBase64(m.data).buffer);
        d.dispatchEvent(new HIDInputReportEvent("inputreport", { device: d, reportId: m.reportId, data }));
      }
    } else if (m.event === "connect") {
      navigator.hid.dispatchEvent(new HIDConnectionEvent("connect", { device: device(m.info) }));
    } else if (m.event === "disconnect") {
      const d = devices.get(m.device);
      devices.delete(m.device);
      if (d) {
        state.get(d).status = "closed";
        navigator.hid.dispatchEvent(new HIDConnectionEvent("disconnect", { device: d }));
      }
    } else if (m.event === "lost") {
      // The app stopped. Fail what is pending instead of leaving the page waiting.
      for (const w of waiting.values()) w.reject(fail("NetworkError"));
      waiting.clear();
      for (const d of devices.values()) state.get(d).status = "closed";
    }
  }

  // Adds an "onx" property that behaves like a normal event handler.
  const handler = (proto, type) => {
    const set = new WeakMap();
    Object.defineProperty(proto, "on" + type, {
      configurable: true, enumerable: true,
      get() { return set.get(this)?.fn ?? null; },
      set(fn) {
        const old = set.get(this);
        if (old) this.removeEventListener(type, old.run);
        set.delete(this);
        if (typeof fn !== "function") return;
        const run = e => fn.call(this, e);
        set.set(this, { fn, run });
        this.addEventListener(type, run);
      },
    });
  };

  const freeze = o => {
    if (o && typeof o === "object") Object.values(o).forEach(freeze);
    return Object.freeze(o);
  };
  const base64 = data => {
    if (data instanceof ArrayBuffer) return new Uint8Array(data).toBase64();
    if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength).toBase64();
    throw new TypeError("data must be an ArrayBuffer or a view on one");
  };
  const byte = n => {
    n = Math.trunc(Number(n));
    if (!(n >= 0 && n <= 255)) throw new TypeError("reportId must be between 0 and 255");
    return n;
  };

  const state = new WeakMap();
  const device = info => {
    let d = devices.get(info.device);
    if (!d) devices.set(info.device, d = new HIDDevice(make, info));
    return d;
  };

  class HIDDevice extends EventTarget {
    constructor(key, info) {
      if (key !== make) throw new TypeError("Illegal constructor");
      super();
      state.set(this, { info, collections: freeze(info.collections), status: "closed" });
    }
    get opened() { return state.get(this).status === "opened"; }
    get vendorId() { return state.get(this).info.vendorId; }
    get productId() { return state.get(this).info.productId; }
    get productName() { return state.get(this).info.productName; }
    get collections() { return state.get(this).collections; }

    async open() {
      const s = state.get(this);
      if (s.status !== "closed") throw fail("InvalidStateError");
      s.status = "opening";
      try {
        await call("open", { device: s.info.device });
        s.status = "opened";
      } catch (e) {
        s.status = "closed";
        throw e;
      }
    }
    async close() {
      const s = state.get(this);
      if (s.status === "closed") return;
      if (s.status !== "opened") throw fail("InvalidStateError");
      s.status = "closing";
      try { await call("close", { device: s.info.device }); } finally { s.status = "closed"; }
    }
    async forget() {
      const s = state.get(this);
      await call("forget", { device: s.info.device });
      for (const [id, d] of devices) {
        const o = state.get(d);
        if (o.info.vendorId === s.info.vendorId && o.info.productId === s.info.productId) {
          o.status = "forgotten";
          devices.delete(id);
        }
      }
    }
    async sendReport(reportId, data) { await transfer(this, "send", reportId, base64(data)); }
    async sendFeatureReport(reportId, data) { await transfer(this, "sendFeature", reportId, base64(data)); }
    async receiveFeatureReport(reportId) {
      return new DataView(Uint8Array.fromBase64(await transfer(this, "getFeature", reportId)).buffer);
    }
  }
  const transfer = (d, cmd, reportId, data) => {
    const s = state.get(d);
    if (s.status !== "opened") throw fail("InvalidStateError");
    return call(cmd, { device: s.info.device, reportId: byte(reportId), data });
  };
  handler(HIDDevice.prototype, "inputreport");

  class HID extends EventTarget {
    constructor(key) {
      if (key !== make) throw new TypeError("Illegal constructor");
      super();
    }
    async getDevices() { return (await call("list")).map(device); }
    async requestDevice(options) {
      const check = (list, name) => {
        if (!Array.isArray(list)) throw new TypeError(`${name} must be an array`);
        return list.map(f => {
          const out = {};
          for (const k of ["vendorId", "productId", "usagePage", "usage"]) if (f?.[k] !== undefined) out[k] = Number(f[k]);
          if (!Object.keys(out).length) throw new TypeError("A filter must not be empty");
          if ("productId" in out && !("vendorId" in out)) throw new TypeError("productId needs vendorId");
          if ("usage" in out && !("usagePage" in out)) throw new TypeError("usage needs usagePage");
          return out;
        });
      };
      const filters = check(options?.filters, "filters");
      let exclusionFilters;
      if (options.exclusionFilters !== undefined) {
        exclusionFilters = check(options.exclusionFilters, "exclusionFilters");
        if (!exclusionFilters.length) throw new TypeError("exclusionFilters must not be empty");
      }
      return (await call("request", { filters, exclusionFilters })).map(device);
    }
  }
  handler(HID.prototype, "connect");
  handler(HID.prototype, "disconnect");

  class HIDConnectionEvent extends Event {
    #device;
    constructor(type, init) { super(type, init); this.#device = init.device; }
    get device() { return this.#device; }
  }
  class HIDInputReportEvent extends Event {
    #init;
    constructor(type, init) { super(type, init); this.#init = init; }
    get device() { return this.#init.device; }
    get reportId() { return this.#init.reportId; }
    get data() { return this.#init.data; }
  }

  for (const c of [HID, HIDDevice, HIDConnectionEvent, HIDInputReportEvent]) {
    Object.defineProperty(c.prototype, Symbol.toStringTag, { value: c.name, configurable: true });
    Object.defineProperty(window, c.name, { value: c, configurable: true, writable: true });
  }
  const hid = new HID(make);
  Object.defineProperty(Navigator.prototype, "hid", { get: () => hid, configurable: true, enumerable: true });
})();
