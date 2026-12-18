const params = new URLSearchParams(window.location.search);
const rawTarget = params.get("target") || "";
const urlBox = document.getElementById("blocked-url");

function sendMsg(payload) {
  if (typeof browser !== "undefined" && browser.runtime?.sendMessage) {
    return browser.runtime.sendMessage(payload);
  }
  return new Promise((resolve) => chrome.runtime.sendMessage(payload, resolve));
}

let safeTarget = "";
try {
  const u = new URL(rawTarget);
  if (u.protocol === "http:" || u.protocol === "https:") {
    safeTarget = u.toString();
  }
} catch {}

urlBox.textContent = safeTarget || "Blocked website";

async function checkReconnected() {
  try {
    const status = await sendMsg({ type: "getStatus" });
    if (!status || !status.connected) return;
    if (!status.locked && safeTarget) {
      window.location.replace(safeTarget);
    } else if (status.locked) {
      const targetParam = safeTarget ? `?target=${encodeURIComponent(safeTarget)}` : "";
      window.location.replace(`http://127.0.0.1:${status.serverPort}/challenge${targetParam}`);
    }
  } catch {}
}

setInterval(checkReconnected, 2000);
checkReconnected();
