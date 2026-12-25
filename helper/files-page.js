// Runs inside the page, only on sites where "Open files and folders" is on.
// Provides Chrome's file pickers with what Firefox has: a file chooser to read, a download to save.
// Folders are read-only, because a web page in Firefox has no way to write into one.
(() => {
  if ("showOpenFilePicker" in window || !window.isSecureContext) return;
  const refuse = why => new DOMException(why, "NotAllowedError");

  const choose = setup => new Promise((resolve, reject) => {
    if (!navigator.userActivation.isActive) return reject(new DOMException("Must be handling a user gesture.", "SecurityError"));
    const input = Object.assign(document.createElement("input"), { type: "file" }, setup);
    input.addEventListener("change", () => resolve([...input.files]));
    input.addEventListener("cancel", () => reject(new DOMException("The user aborted a request.", "AbortError")));
    input.click();
  });

  // Real handle classes exist in Firefox (for private storage), so `instanceof` checks keep working.
  class PickedFile {
    #file;
    constructor(file) { this.#file = file; }
    get kind() { return "file"; }
    get name() { return this.#file.name; }
    async getFile() { return this.#file; }
    async isSameEntry(other) { return other === this; }
    async queryPermission() { return "granted"; }
    async requestPermission() { return "granted"; }
    async createWritable({ keepExistingData = false } = {}) {
      let blob = keepExistingData ? this.#file : new Blob(), at = 0;
      const put = async c => {
        if (c?.type === "seek") { at = c.position; return; }
        if (c?.type === "truncate") {
          blob = c.size <= blob.size ? blob.slice(0, c.size) : new Blob([blob, new Uint8Array(c.size - blob.size)]);
          at = Math.min(at, c.size);
          return;
        }
        if (c?.type === "write") { at = c.position ?? at; c = c.data; }
        const data = new Blob([c]);
        const gap = Math.max(0, at - blob.size);
        blob = new Blob([blob.slice(0, at), new Uint8Array(gap), data, blob.slice(at + data.size)]);
        at += data.size;
      };
      const stream = new WritableStream({
        write: put,
        close: () => {
          this.#file = new File([blob], this.name, { type: this.#file.type });
          const url = URL.createObjectURL(this.#file);
          Object.assign(document.createElement("a"), { href: url, download: this.name }).click();
          setTimeout(() => URL.revokeObjectURL(url), 60000);
        },
      });
      const send = async c => { const w = stream.getWriter(); try { await w.write(c); } finally { w.releaseLock(); } };
      return Object.assign(stream, {
        write: send,
        seek: position => send({ type: "seek", position }),
        truncate: size => send({ type: "truncate", size }),
      });
    }
  }

  class PickedFolder {
    #name; #items;
    constructor(name, items) { this.#name = name; this.#items = items; }
    get kind() { return "directory"; }
    get name() { return this.#name; }
    async *entries() { yield* this.#items; }
    async *keys() { yield* this.#items.keys(); }
    async *values() { yield* this.#items.values(); }
    [Symbol.asyncIterator]() { return this.entries(); }
    async isSameEntry(other) { return other === this; }
    async queryPermission(o) { return o?.mode === "readwrite" ? "denied" : "granted"; }
    async requestPermission(o) { return this.queryPermission(o); }
    #get(name, kind, options) {
      const found = this.#items.get(name);
      if (found?.kind === kind) return found;
      if (found) throw new DOMException("The entry is not of the requested type.", "TypeMismatchError");
      if (options?.create) throw refuse("Firefox can't write into this folder.");
      throw new DOMException("The entry was not found.", "NotFoundError");
    }
    async getFileHandle(name, options) { return this.#get(name, "file", options); }
    async getDirectoryHandle(name, options) { return this.#get(name, "directory", options); }
    async removeEntry() { throw refuse("Firefox can't change this folder."); }
    async resolve(handle) {
      for (const [name, item] of this.#items) {
        if (item === handle) return [name];
        const below = item.kind === "directory" && await item.resolve(handle);
        if (below) return [name, ...below];
      }
      return handle === this ? [] : null;
    }
  }
  Object.setPrototypeOf(PickedFile.prototype, FileSystemFileHandle.prototype);
  Object.setPrototypeOf(PickedFolder.prototype, FileSystemDirectoryHandle.prototype);

  const accept = types => (types ?? []).flatMap(t => Object.entries(t.accept ?? {}).flat(2)).join(",");
  const define = (name, value) => Object.defineProperty(window, name, { value, configurable: true, writable: true });

  define("showOpenFilePicker", async ({ multiple = false, types, excludeAcceptAllOption } = {}) =>
    // Chrome lets people switch to "all files"; Firefox's chooser offers that by itself.
    (await choose({ multiple, accept: accept(types) })).map(f => new PickedFile(f)));

  define("showSaveFilePicker", async ({ suggestedName, types } = {}) => {
    if (!navigator.userActivation.isActive) throw new DOMException("Must be handling a user gesture.", "SecurityError");
    const [type, ext] = Object.entries(types?.[0]?.accept ?? {})[0] ?? ["", ""];
    return new PickedFile(new File([], suggestedName || "untitled" + ([ext].flat()[0] ?? ""), { type }));
  });

  define("showDirectoryPicker", async ({ mode } = {}) => {
    const files = await choose({ webkitdirectory: true });
    const tree = new Map();
    for (const f of files) {
      const path = f.webkitRelativePath.split("/");
      let level = tree;
      for (const dir of path.slice(0, -1)) {
        if (!(level.get(dir) instanceof Map)) level.set(dir, new Map());
        level = level.get(dir);
      }
      level.set(path.at(-1), new PickedFile(f));
    }
    const build = (name, m) => new PickedFolder(name, new Map([...m].map(([n, v]) => [n, v instanceof Map ? build(n, v) : v])));
    const [name, items] = [...tree][0] ?? ["folder", new Map()];
    return build(name, items);
  });
})();
