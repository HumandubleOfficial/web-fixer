// Applies every tweak to a throwaway profile, checks Firefox accepts them, then checks undo.
// Run: cargo test --no-run && node tests/tweaks.e2e.mjs
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import assert from "node:assert/strict";
import { firefox } from "./firefox.mjs";

const built = execFileSync("cargo", ["test", "--no-run", "--message-format=json"], { stdio: ["ignore", "pipe", "ignore"] }).toString();
const exe = built.trim().split("\n").map(l => JSON.parse(l)).findLast(m => m.executable).executable;
const options = { helper: false, prefs: { "remote.prefs.recommended": false, "my.own.setting": 7 } };

const look = f => f.chrome(`const b = Services.prefs, get = n => b.getPrefType(n) === b.PREF_BOOL ? b.getBoolPref(n) : b.getPrefType(n) === b.PREF_INT ? b.getIntPref(n) : b.getPrefType(n) === b.PREF_STRING ? b.getStringPref(n) : null;
  const names = ${JSON.stringify([...readFileSync("src/tweaks.rs", "utf8").matchAll(/pref: "([^"]+)"/g)].map(m => m[1]))};
  const perm = (u, t) => Services.perms.testPermissionFromPrincipal(Services.scriptSecurityManager.createContentPrincipalFromOrigin(u), t);
  return { prefs: Object.fromEntries(names.map(n => [n, get(n)])), own: get("my.own.setting"),
    blocking: ["privacy.trackingprotection.enabled", "privacy.trackingprotection.socialtracking.enabled", "privacy.trackingprotection.emailtracking.enabled", "network.cookie.cookieBehavior", "privacy.fingerprintingProtection"].map(get),
    sites: ["https://example.com", "https://other.com"].map(u => [perm(u, "trackingprotection"), perm(u, "popup")]) }`);

let f = await firefox(options);
const { root, appdata } = f;
try {
  const before = await look(f);
  await f.close({ keep: true });
  mkdirSync(appdata + "/Mozilla/Firefox", { recursive: true });
  writeFileSync(appdata + "/Mozilla/Firefox/profiles.ini", `[Install1]\nDefault=${f.profile}\n`);
  const apply = mode => execFileSync(exe, ["e2e_apply", "--ignored"], { env: { ...process.env, APPDATA: appdata, WEBFIXER_E2E: mode } });

  apply("maximum");
  f = await firefox({ ...options, reuse: root });
  const on = await look(f);
  await f.close({ keep: true });
  console.log(on);
  for (const m of readFileSync("src/tweaks.rs", "utf8").matchAll(/pref: "([^"]+)", value: "(.*?)", preset/g)) {
    assert.equal(on.prefs[m[1]], JSON.parse(m[2].replaceAll('\\"', '"')), m[1]);
  }
  assert.equal(on.blocking[0], true, "strict really blocks trackers");
  assert.deepEqual(on.sites, [[1, 1], [0, 0]], "only the chosen site is exempt");
  assert.equal(on.own, 7, "the user's own user.js still applies");

  apply("none");
  f = await firefox({ ...options, reuse: root });
  const after = await look(f);
  await f.close({ keep: true });
  assert.deepEqual(after, before, "undo gives back exactly the old behaviour");
  console.log("PASS tweaks");
} finally {
  await f.close({ keep: true }).catch(() => {});
  rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
