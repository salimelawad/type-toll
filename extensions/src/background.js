import { urlMatchesAnyRule } from "./matcher.js";

const api = typeof browser !== "undefined" ? browser : chrome;
const actionApi = api.action || api.browserAction;
const DEFAULT_PORT = 47823;
const FALLBACK_PORTS = [47823, 17823, 27823, 37823, 18723];
const HEARTBEAT_MS = 2000;
const RECONNECT_MS = 2000;
const EXT_VERSION = api.runtime.getManifest?.().version || "0.1.0";

const state = {
  connected: false,
  locked: true, // Always fail-closed until desktop app says unlocked
  unlockedUntilMs: null,
  unlimited: false,
  serverPort: DEFAULT_PORT,
  rules: [],
  browserFamily: "chrome",
  debugInfo: "Connecting...",
};

let ws = null;
let wsConnected = false;
let wsConnectTimer = null;
let heartbeatTimer = null;
let reconnectTimer = null;
let httpPollTimer = null;
let httpHeartbeatInFlight = false;
let wsAttempt = 0;

async function detectBrowserFamily() {
  try {
    if (typeof browser !== "undefined" && browser.runtime?.getBrowserInfo) {
      const info = await browser.runtime.getBrowserInfo();
      const name = (info?.name || "").toLowerCase();
      if (name.includes("librewolf")) return "librewolf";
      if (name.includes("waterfox")) return "waterfox";
      if (name.includes("zen")) return "zen";
      if (name.includes("floorp")) return "floorp";
      return "firefox";
    }
  } catch {}

  try {
    const brands = navigator.userAgentData?.brands || [];
    for (const b of brands) {
      const name = (b.brand || "").toLowerCase();
      if (name.includes("edge")) return "edge";
      if (name.includes("brave")) return "brave";
      if (name.includes("opera")) return "opera";
      if (name.includes("vivaldi")) return "vivaldi";
      if (name.includes("arc")) return "arc";
    }
  } catch {}

  try {
    if (navigator.brave && (await navigator.brave.isBrave?.())) {
      return "brave";
    }
  } catch {}

  const ua = (navigator.userAgent || "").toLowerCase();
  if (ua.includes("firefox/")) return "firefox";
  if (ua.includes("edg/")) return "edge";
  if (ua.includes("opr/") || ua.includes("opera")) return "opera";
  if (ua.includes("vivaldi/")) return "vivaldi";
  return "chrome";
}

function isEffectivelyLocked() {
  if (!state.connected) return true; // Fail-closed when desktop app is unreachable
  if (state.locked) return true;
  if (!state.unlimited && state.unlockedUntilMs && Date.now() >= state.unlockedUntilMs) {
    return true;
  }
  return false;
}

function updateBadge() {
  const locked = isEffectivelyLocked();
  if (!actionApi) return;
  try {
    if (!state.connected) {
      actionApi.setBadgeText({ text: "OFF" });
      actionApi.setBadgeBackgroundColor({ color: "#b45309" });
    } else if (locked) {
      actionApi.setBadgeText({ text: "" });
    } else {
      actionApi.setBadgeText({ text: "ON" });
      actionApi.setBadgeBackgroundColor({ color: "#059669" });
    }
  } catch {}
}

function redirectTargetFor(url) {
  const encoded = encodeURIComponent(url);
  if (state.connected) {
    return `http://127.0.0.1:${state.serverPort}/challenge?target=${encoded}`;
  }
  return api.runtime.getURL(`blocked.html?target=${encoded}`);
}

async function enforceUrlOnTab(tabId, url) {
  if (!tabId || !url) return;
  if (!isEffectivelyLocked()) return;
  if (!urlMatchesAnyRule(url, state.rules)) return;

  const destination = redirectTargetFor(url);
  try {
    await api.tabs.update(tabId, { url: destination });
  } catch {}
}

async function enforceAllOpenTabs() {
  if (!isEffectivelyLocked()) return;
  try {
    const tabs = await api.tabs.query({});
    for (const tab of tabs) {
      if (tab.id && tab.url) {
        await enforceUrlOnTab(tab.id, tab.url);
      }
    }
  } catch {}
}

function sendHeartbeat() {
  if (!ws || ws.readyState !== WebSocket.OPEN) return;
  try {
    ws.send(
      JSON.stringify({
        type: "heartbeat",
        browser: state.browserFamily,
        version: EXT_VERSION,
      })
    );
  } catch {}
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connectWebSocket();
  }, RECONNECT_MS);
}

async function applyServerState(msg, sourceLabel) {
  if (!msg || msg.type !== "state") return;
  state.connected = true;
  state.debugInfo = `Connected (${sourceLabel})`;
  state.locked = Boolean(msg.locked);
  state.unlockedUntilMs = msg.unlockedUntilMs ?? null;
  state.unlimited = Boolean(msg.unlimited);
  state.serverPort = msg.serverPort || DEFAULT_PORT;
  state.rules = Array.isArray(msg.rules) ? msg.rules : [];

  // Persist cached blocklist for fail-closed protection
  await api.storage.local.set({
    rules: state.rules,
    serverPort: state.serverPort,
  });

  updateBadge();
  if (isEffectivelyLocked()) {
    await enforceAllOpenTabs();
  }
}

async function postHeartbeatToPort(port, timeoutMs = 2500) {
  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  const timeoutId = controller ? setTimeout(() => controller.abort(), timeoutMs) : null;
  try {
    const res = await fetch(`http://127.0.0.1:${port}/api/heartbeat`, {
      method: "POST",
      headers: { "Content-Type": "text/plain" },
      body: JSON.stringify({
        browser: state.browserFamily,
        version: EXT_VERSION,
      }),
      cache: "no-store",
      signal: controller?.signal,
    });
    if (timeoutId) clearTimeout(timeoutId);
    if (!res.ok) {
      throw new Error(`HTTP ${res.status}`);
    }
    const data = await res.json();
    if (!data || data.type !== "state") {
      throw new Error("Unexpected response");
    }
    return { port, data };
  } catch (err) {
    if (timeoutId) clearTimeout(timeoutId);
    throw err;
  }
}

async function discoverActivePort() {
  const candidates = FALLBACK_PORTS.filter((p) => p !== state.serverPort);
  if (candidates.length === 0) throw new Error("No fallback ports");
  return await new Promise((resolve, reject) => {
    let remaining = candidates.length;
    let settled = false;
    let lastErr = null;
    for (const port of candidates) {
      postHeartbeatToPort(port, 2500)
        .then((result) => {
          if (!settled) {
            settled = true;
            resolve(result);
          }
        })
        .catch((err) => {
          lastErr = err;
          remaining -= 1;
          if (!settled && remaining === 0) {
            reject(lastErr || new Error("No local server found"));
          }
        });
    }
  });
}

async function sendHttpHeartbeat() {
  if (wsConnected || httpHeartbeatInFlight) return;
  httpHeartbeatInFlight = true;
  try {
    let result;
    try {
      result = await postHeartbeatToPort(state.serverPort, 2500);
    } catch (primaryErr) {
      try {
        result = await discoverActivePort();
      } catch {
        throw primaryErr;
      }
    }

    const portChanged = result.port !== state.serverPort;
    state.serverPort = result.port;
    await applyServerState(result.data, `HTTP:${result.port}`);

    if (portChanged) {
      if (ws) {
        try {
          ws.close();
        } catch {}
      } else {
        connectWebSocket();
      }
    }
  } catch (err) {
    if (!wsConnected) {
      const wasConnected = state.connected;
      state.connected = false;
      state.locked = true;
      state.debugInfo = `Offline (${err?.message || err})`;
      updateBadge();
      if (wasConnected) {
        enforceAllOpenTabs();
      }
    }
  } finally {
    httpHeartbeatInFlight = false;
  }
}

function startHttpFallbackPolling() {
  if (httpPollTimer) return;
  httpPollTimer = setInterval(() => {
    if (!wsConnected) {
      sendHttpHeartbeat();
    }
  }, HEARTBEAT_MS);
}

function connectWebSocket() {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
    return;
  }

  const host = wsAttempt % 2 === 0 ? "127.0.0.1" : "localhost";
  wsAttempt += 1;
  const wsUrl = `ws://${host}:${state.serverPort}/ws`;
  if (!state.connected) {
    state.debugInfo = `Connecting to ${wsUrl}...`;
  }

  try {
    ws = new WebSocket(wsUrl);
  } catch (err) {
    wsConnected = false;
    scheduleReconnect();
    return;
  }

  // Guard against Firefox's WebSocket reconnect backoff hanging in CONNECTING
  if (wsConnectTimer) clearTimeout(wsConnectTimer);
  wsConnectTimer = setTimeout(() => {
    if (ws && ws.readyState === WebSocket.CONNECTING) {
      try {
        ws.close();
      } catch {}
    }
  }, 4000);

  ws.onopen = () => {
    if (wsConnectTimer) {
      clearTimeout(wsConnectTimer);
      wsConnectTimer = null;
    }
    wsConnected = true;
    state.connected = true;
    state.debugInfo = `Connected (${wsUrl})`;
    sendHeartbeat();
    if (heartbeatTimer) clearInterval(heartbeatTimer);
    heartbeatTimer = setInterval(sendHeartbeat, HEARTBEAT_MS);
    updateBadge();
  };

  ws.onmessage = async (event) => {
    try {
      const msg = JSON.parse(event.data);
      await applyServerState(msg, wsUrl);
    } catch {}
  };

  ws.onclose = () => {
    if (wsConnectTimer) {
      clearTimeout(wsConnectTimer);
      wsConnectTimer = null;
    }
    ws = null;
    wsConnected = false;
    if (heartbeatTimer) {
      clearInterval(heartbeatTimer);
      heartbeatTimer = null;
    }
    // Immediately probe HTTP so we stay connected if WS was stalled, or fail-closed if app died
    sendHttpHeartbeat();
    scheduleReconnect();
  };

  ws.onerror = () => {
    try {
      ws?.close();
    } catch {}
  };
}

// Intercept full navigations, SPA route changes (e.g. YouTube Shorts), and tab updates
api.webNavigation.onBeforeNavigate.addListener((details) => {
  if (details.frameId === 0) {
    enforceUrlOnTab(details.tabId, details.url);
  }
});

api.webNavigation.onHistoryStateUpdated.addListener((details) => {
  if (details.frameId === 0) {
    enforceUrlOnTab(details.tabId, details.url);
  }
});

api.webNavigation.onReferenceFragmentUpdated.addListener((details) => {
  if (details.frameId === 0) {
    enforceUrlOnTab(details.tabId, details.url);
  }
});

api.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.url) {
    enforceUrlOnTab(tabId, changeInfo.url);
  }
});

// Keepalive alarm ensures the worker wakes back up if suspended during an app outage
try {
  api.alarms.create("typetoll-keepalive", { periodInMinutes: 1 });
} catch {}
api.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "typetoll-keepalive") {
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      connectWebSocket();
    } else {
      sendHeartbeat();
    }
    if (isEffectivelyLocked()) {
      enforceAllOpenTabs();
    }
    updateBadge();
  }
});

function handleRuntimeMessage(msg) {
  if (msg?.type === "getStatus") {
    return {
      connected: state.connected,
      locked: isEffectivelyLocked(),
      unlimited: state.unlimited,
      unlockedUntilMs: state.unlockedUntilMs,
      rulesCount: state.rules.length,
      browserFamily: state.browserFamily,
      serverPort: state.serverPort,
      debugInfo: state.debugInfo,
    };
  }

  if (msg?.type === "lockNow") {
    state.locked = true;
    state.unlockedUntilMs = null;
    state.unlimited = false;
    if (ws && ws.readyState === WebSocket.OPEN) {
      try {
        ws.send(JSON.stringify({ type: "lock" }));
      } catch {}
    } else {
      fetch(`http://127.0.0.1:${state.serverPort}/api/lock`, { method: "POST" }).catch(() => {});
    }
    updateBadge();
    enforceAllOpenTabs();
    return { ok: true };
  }

  return undefined;
}

api.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  const result = handleRuntimeMessage(msg);
  if (result === undefined) return;
  if (typeof browser !== "undefined") {
    return Promise.resolve(result);
  }
  sendResponse(result);
  return true;
});

async function init() {
  state.browserFamily = await detectBrowserFamily();
  try {
    const stored = await api.storage.local.get(["rules", "serverPort"]);
    if (Array.isArray(stored.rules)) {
      state.rules = stored.rules;
    }
    if (typeof stored.serverPort === "number" && stored.serverPort > 0) {
      state.serverPort = stored.serverPort;
    }
  } catch {}
  updateBadge();
  sendHttpHeartbeat();
  startHttpFallbackPolling();
  connectWebSocket();
}

init();
