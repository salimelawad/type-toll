# Type Toll — Design Specification

## Goal & Motivations
Build a lightweight, Cold Turkey–style website blocker that enforces typing friction without invasive OS-level anti-tamper defenses.
* **Zero network interference:** Avoids `hosts` file edits and OS proxies entirely so it never breaks VPNs (e.g., NordVPN), game launchers, or gets bypassed by DNS-over-HTTPS.
* **Full-fledged app UX:** Shipped as a standard installable desktop application. Users never touch config files or folders—all state is managed through the UI and stored transparently in OS app data (`%APPDATA%\TypeToll\`).
* **Windows-first, cross-platform ready:** Targets Windows initially, with OS-specific hooks (power/session events, window/process inspection, autostart) isolated behind a platform abstraction layer for future macOS and Linux support.

---

## Tech Stack
* **Desktop App — Tauri v2 (Rust backend + TypeScript/HTML WebView UI):** Compiles into a standalone Windows installer (`.exe` / `.msi`) with ~25 MB RAM usage and zero runtime prerequisites for end users (uses built-in Windows WebView2). Rust provides clean, direct Win32 API access and compiles cleanly to macOS/Linux later.
* **Browser Extensions — Shared WebExtension codebase (Chromium MV3 + Firefox):** Single TypeScript source packaged with browser-specific manifests to support Chrome, Edge, Brave, Opera, Vivaldi, Arc, and Firefox.

---

## System Architecture (Two-Part System)

### 1. Desktop App & Background Service (`Type Toll`)
* **System Tray & Dashboard:** Runs in the system tray (live lock indicator, one-click **Lock Now**, open dashboard) and launches automatically on login. The dashboard manages blocked sites, passages, watched browsers, and live extension connection status.
* **Stricter-Only Edits While Locked:** While locked, users can add new blocked sites, add passages, or re-lock—but cannot remove sites, delete/edit passages, or untrack browsers until unlocked. This reinforces discipline without fragile OS-level tampering defenses.
* **Local HTTP + WebSocket Server (`127.0.0.1`):** Serves the typing-challenge page and maintains persistent WebSocket connections with browser extensions. Enforces strict `Origin` checks and challenge nonces so arbitrary websites cannot interact with local endpoints.
* **Lock State & Reset Triggers:** Always defaults to **locked on boot**. Re-locks automatically upon:
  1. Unlock timer expiration
  2. Manual **Lock Now** (from tray, dashboard, or extension popup)
  3. **Screen lock, sleep, logout, or shutdown** — handled on Windows via a hidden Win32 message window (`WTS_SESSION_LOCK`, `WTS_SESSION_LOGOFF`, `PBT_APMSUSPEND`, `WM_QUERYENDSESSION`), backed by a wall-clock jump check (>15s tick gap) to reliably catch Windows Modern Standby (`S0ix`).

### 2. Lightweight Browser Extension
* **URL Matching Rules:**
  * *Domain-only rule* (e.g., `youtube.com`) blocks the domain, all subdomains, and all paths (`m.youtube.com`, `youtube.com/shorts`).
  * *Domain + path rule* (e.g., `youtube.com/shorts`) blocks that path on the domain and all subdomains (`subdomain.youtube.com/shorts`), without blocking other paths (`subdomain.youtube.com`).
* **Instant & SPA-Aware Blocking:** Intercepts full navigations *and* client-side route changes (`webNavigation.onHistoryStateUpdated` / tab URL updates) so single-page apps like YouTube Shorts are caught immediately. Upon locking, immediately scans and redirects all matching already-open tabs.
* **WebSocket Heartbeat:** Maintains a WebSocket connection to the local server with a ~2s ping identifying its browser family. Using WebSockets keeps Chromium MV3 service workers alive, pushes lock/unlock changes instantly across tabs, and surfaces extension disablement immediately.
* **Fail-Closed Enforcement:** Caches the latest blocklist in extension local storage. If the desktop app crashes or becomes unreachable, the extension immediately assumes **locked** and redirects blocked sites to an embedded fallback block page until the app reconnects.
* **Toolbar Popup:** Shows current lock status, remaining unlock countdown (or "Unlimited"), and a one-click **Lock Now** button.

---

## Typing Challenge, MC Questions & Unlock Mechanics
* **Passage & MC Rotation:** Selects randomly from the user's saved typing passages and multiple-choice questions (`<question>...</question><a>...</a><a correct="true">...</a><explanation>...</explanation>`, 1 per line bulk import).
  * *Typing Passages:* Passage text is non-selectable, and paste/drag-drop are disabled on the input field.
  * *Multiple Choice Questions:* Answer choices are freshly shuffled on the server every attempt (correctness and explanation are withheld until submission). Answering correctly immediately grants up to **5 minutes** and displays the explanation; answering incorrectly locks out re-guessing and requires typing the explanation (≤ 5% error rate) to earn the **5 minutes** instead.
* **Global Unlock & Stackable 5-Minute Increments:** Completing a passage or MC question unlocks **all** blocked sites globally for up to **5 minutes** (1–5 min selectable, strictly capped at 5 min per challenge). Users can continue submitting additional random challenges to stack extra +5-minute increments onto their remaining unlock timer until manually locked or a reset trigger fires.
* **≤ 5% Error Tolerance:** Validated using Levenshtein edit distance (`edit_distance / passage_length <= 0.05`) with real-time character highlighting and accuracy feedback. Edit-distance scoring prevents a single missed space from failing the entire passage while still requiring faithful typing.

---

## Cross-Browser Enforcement (Heartbeat Watchdog)
While locked, the background service checks running browsers every ~1.5 seconds against a configurable watchlist (`chrome`, `msedge`, `firefox`, `brave`, `opera`, `vivaldi`, `arc`, etc.) and terminates any browser lacking a fresh extension heartbeat (within ~5 seconds).
* **Per-Browser Attribution:** Heartbeats are tracked per browser family so an active extension in Chrome cannot keep an unprotected Edge or Firefox window alive.
* **Visible-Window Filtering:** Only enforces on browser processes owning a visible top-level window, avoiding false-positive kill loops against headless background helpers (e.g., Edge Startup Boost, crashpad, auto-updaters).
* **Startup Grace Period (~7s):** Newly opened browser windows get a brief grace window so their extension service worker can initialize and establish a heartbeat before enforcement triggers.
* **First-Run Onboarding:** Watchdog termination stays paused during initial setup until the user adds at least one passage and connects a browser extension, ensuring the app never kills the browser while the user is setting it up.
