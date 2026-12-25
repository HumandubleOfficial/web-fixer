// Isolated from the page. Passes messages between it and the background script.
(() => {
  let page, background;

  const connect = () => {
    background = browser.runtime.connect({ name: "hid" });
    background.onMessage.addListener(m => page.postMessage(m));
    // The next message reconnects, so a restarted app works without reloading the page.
    background.onDisconnect.addListener(() => {
      background = null;
      page.postMessage({ event: "lost" });
    });
  };

  // The page script may announce itself twice, depending on which script loads first. The newest channel wins.
  window.addEventListener("message", e => {
    if (e.source !== window || e.data !== "webfixer-hid" || !e.ports[0]) return;
    e.stopImmediatePropagation();
    page = e.ports[0];
    page.onmessage = ({ data: m }) => {
      // The page cannot fake this check: it reads the browser's own record of a real click or key press.
      if (m.cmd === "request" && !navigator.userActivation.isActive) {
        page.postMessage({ id: m.id, error: "SecurityError" });
        return;
      }
      if (!background) connect();
      background.postMessage(m);
    };
    // Connect now, so plug-in events arrive even before the page asks for anything.
    if (!background) connect();
  }, true);
  document.dispatchEvent(new Event("webfixer-hid-ready"));
})();
