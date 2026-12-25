const tab = Number(location.search.slice(1));
const $ = id => document.getElementById(id);
let shown = "";

async function refresh() {
  const { gone, host, devices } = await browser.runtime.sendMessage({ tab });
  if (gone) return window.close();
  $("host").textContent = host;
  $("empty").hidden = devices.length > 0;
  if (JSON.stringify(devices) === shown) return;
  shown = JSON.stringify(devices);
  const chosen = new FormData($("form")).get("device");
  $("list").replaceChildren(...devices.map(d => {
    const label = document.createElement("label"), input = document.createElement("input");
    Object.assign(input, { type: "radio", name: "device", value: d.key, checked: d.key === chosen });
    label.append(input, d.name.trim() || `Unnamed device (${d.vendorId.toString(16)}:${d.productId.toString(16)})`);
    return label;
  }));
  $("connect").disabled = !new FormData($("form")).get("device");
}

async function finish(choose) {
  await browser.runtime.sendMessage({ tab, choose });
  window.close();
}

$("form").addEventListener("change", () => { $("connect").disabled = false; });
$("form").addEventListener("submit", e => { e.preventDefault(); finish(new FormData($("form")).get("device")); });
$("cancel").addEventListener("click", () => finish(null));
addEventListener("keydown", e => { if (e.key === "Escape") finish(null); });
refresh();
setInterval(refresh, 1500); // shows a device plugged in while the window is open
