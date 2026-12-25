// The file and folder fix in real Firefox. The file window itself is replaced by a stand-in that "chooses" test files.
// Run: cargo build && node tests/files.e2e.mjs
import { createServer } from "node:http";
import assert from "node:assert/strict";
import { firefox } from "./firefox.mjs";

const server = createServer((_, r) => r.setHeader("content-type", "text/html").end("<!doctype html>x")).listen(0);
const f = await firefox({ sites: { localhost: { files: true } } });
try {
  await f.go(`http://localhost:${server.address().port}/`);
  const run = code => f.run(code, f.page, true);
  assert.equal(await f.run("try { await showOpenFilePicker() } catch (e) { return e.name }"), "SecurityError", "needs a click");
  await run(`const mk = (text, path) => { const x = new File([text], path.split("/").at(-1)); Object.defineProperty(x, "webkitRelativePath", { value: path }); return x; };
    HTMLInputElement.prototype.click = function () {
      window.asked = { multiple: this.multiple, accept: this.accept, folder: this.webkitdirectory };
      if (window.cancelNext) { window.cancelNext = false; return this.dispatchEvent(new Event("cancel")); }
      const files = this.webkitdirectory ? [mk("one", "proj/a.txt"), mk("two", "proj/src/b.txt")] : [mk("hello", "note.txt")];
      Object.defineProperty(this, "files", { value: files });
      this.dispatchEvent(new Event("change"));
    };
    HTMLAnchorElement.prototype.click = function () { window.saved = [this.download, this.href]; };`);

  assert.deepEqual(await run(`const [h] = await showOpenFilePicker({ types: [{ accept: { "text/plain": [".txt", ".md"] } }] });
    return [h.kind, h.name, await (await h.getFile()).text(), h instanceof FileSystemFileHandle, asked.accept]`),
    ["file", "note.txt", "hello", true, "text/plain,.txt,.md"]);
  assert.equal(await run("window.cancelNext = true; try { await showOpenFilePicker() } catch (e) { return e.name }"), "AbortError");

  assert.deepEqual(await run(`const h = await showSaveFilePicker({ suggestedName: "out.txt" }); const w = await h.createWritable();
    await w.write("hello world"); await w.write({ type: "write", position: 6, data: "THERE" }); await w.truncate(8); await w.seek(10); await w.write(new Uint8Array([33])); await w.close();
    const t = await (await fetch(saved[1])).text(); return [saved[0], t, await (await h.getFile()).text() === t]`),
    ["out.txt", "hello TH\0\0!", true]);
  assert.deepEqual(await run(`const [h] = await showOpenFilePicker(); const w = await h.createWritable({ keepExistingData: true });
    await w.seek(5); await w.write(" you"); await w.close(); return [saved[0], await (await h.getFile()).text()]`), ["note.txt", "hello you"]);

  assert.deepEqual(await run(`const d = await showDirectoryPicker({ mode: "readwrite" }); const names = []; for await (const [n, h] of d) names.push(n + ":" + h.kind);
    const src = await d.getDirectoryHandle("src"), b = await src.getFileHandle("b.txt"); const err = async p => { try { await p } catch (e) { return e.name } };
    return [d.name, names, await (await b.getFile()).text(), await d.resolve(b), await d.queryPermission({ mode: "readwrite" }),
      await err(d.getFileHandle("nope")), await err(d.getFileHandle("new", { create: true })), await err(d.getFileHandle("src")), d instanceof FileSystemDirectoryHandle]`),
    ["proj", ["a.txt:file", "src:directory"], "two", ["src", "b.txt"], "denied", "NotFoundError", "NotAllowedError", "TypeMismatchError", true]);
  console.log("PASS files");
} finally { await f.close(); server.close(); }
