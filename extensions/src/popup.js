const api = typeof browser !== "undefined" ? browser : chrome;
const pill = document.getElementById("status-pill");
const meta = document.getElementById("meta");
const btn = document.getElementById("action-btn");

let currentStatus = null;

function sendMsg(payload) {
  if (typeof browser !== "undefined" && browser.runtime?.sendMessage) {
    return browser.runtime.sendMessage(payload);
  }
  return new Promise((resolve) => chrome.runtime.sendMessage(payload, resolve));
}

function formatRemaining(ms) {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) return `${h}h ${m}m ${s}s remaining`;
  if (m > 0) return `${m}m ${s}s remaining`;
  return `${s}s remaining`;
}

function render(status) {
  currentStatus = status;
  if (!status.connected) {
    pill.textContent = "OFFLINE (LOCKED)";
    pill.className = "pill offline";
    const diag = status.debugInfo ? ` (${status.debugInfo})` : "";
    meta.textContent = `Desktop app unreachable. Blocking ${status.rulesCount} cached site(s) in fail-closed mode.${diag}`;
    btn.textContent = "Start Type Toll App to Unlock";
    btn.className = "";
    btn.disabled = true;
    return;
  }

  if (status.locked) {
    pill.textContent = "LOCKED";
    pill.className = "pill locked";
    meta.textContent = `Protecting ${status.rulesCount} site rule(s) on ${status.browserFamily}.`;
    btn.textContent = "Open Unlock Challenge";
    btn.className = "";
    btn.disabled = false;
  } else {
    pill.textContent = "UNLOCKED";
    pill.className = "pill unlocked";
    const timeText = status.unlimited
      ? "Unlimited (until locked or sleep)"
      : formatRemaining((status.unlockedUntilMs || 0) - Date.now());
    meta.textContent = `${timeText} • ${status.rulesCount} site rule(s).`;
    btn.textContent = "Lock Now";
    btn.className = "danger";
    btn.disabled = false;
  }
}

async function refresh() {
  try {
    const res = await sendMsg({ type: "getStatus" });
    if (res) render(res);
  } catch {}
}

btn.addEventListener("click", async () => {
  if (!currentStatus || !currentStatus.connected) return;
  if (currentStatus.locked) {
    api.tabs.create({ url: `http://127.0.0.1:${currentStatus.serverPort}/challenge` });
    window.close();
  } else {
    await sendMsg({ type: "lockNow" });
    refresh();
  }
});

refresh();
setInterval(refresh, 1000);
