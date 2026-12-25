// Runs inside the page, only on sites where "Act as Chrome" is on. Matches the headers in background.js.
(() => {
  // Firefox copies the changed request header into navigator.userAgent, so the version is already there.
  const v = /Chrome\/(\d+)/.exec(navigator.userAgent)?.[1];
  if (!v) return;
  const agent = `5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${v}.0.0.0 Safari/537.36`;
  const brands = Object.freeze([
    { brand: "Google Chrome", version: v }, { brand: "Chromium", version: v }, { brand: "Not A(Brand", version: "24" },
  ]);
  const basic = { brands, mobile: false, platform: "Windows" };
  const data = {
    ...basic,
    toJSON: () => basic,
    getHighEntropyValues: async () => ({
      ...basic, architecture: "x86", bitness: "64", model: "", platformVersion: "15.0.0", uaFullVersion: `${v}.0.0.0`,
      fullVersionList: brands.map(b => ({ ...b, version: `${b.version}.0.0.0` })),
    }),
  };
  const fake = { userAgent: "Mozilla/" + agent, appVersion: agent, vendor: "Google Inc.", productSub: "20030107", userAgentData: data, oscpu: undefined };
  for (const [name, value] of Object.entries(fake)) {
    Object.defineProperty(Navigator.prototype, name, { get: () => value, configurable: true, enumerable: true });
  }
  window.chrome ??= { runtime: {}, app: {}, csi() {}, loadTimes() {} };
})();
