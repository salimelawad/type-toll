# Type Toll

A lightweight, rotating-passage website blocker for Windows (built with a cross-platform architecture for future macOS and Linux support).

## How It Works
1. **Desktop App (`Type Toll`):** Runs quietly in the Windows system tray, manages your blocked sites and passages in a native desktop UI (no manual config files or folders), listens for OS lock/sleep/logout/shutdown triggers, serves the local typing-challenge page (`127.0.0.1:47823`), and runs the cross-browser heartbeat watchdog.
2. **Browser Extensions (Chromium MV3 & Firefox):** Maintain a persistent WebSocket heartbeat with the desktop app, instantly block matching domains/paths (including SPA navigations like YouTube Shorts), and fail closed using a cached blocklist if the desktop app ever stops running.

## Using the Built App
* **Windows Installer:** Built into `src-tauri/target/release/bundle/nsis/` (`.exe`) and `src-tauri/target/release/bundle/msi/` (`.msi`). End users need no runtime installs.
* **Browser Extensions:**
  * **Chrome / Edge / Brave / Opera / Vivaldi / Arc:** Open `chrome://extensions` (or `edge://extensions`), enable **Developer mode**, click **Load unpacked**, and select `extensions/dist/chromium`. Enable **Allow in Incognito** if desired.
  * **Firefox / LibreWolf / Waterfox / Zen:** Open `about:debugging#/runtime/this-firefox`, click **Load Temporary Add-on**, and select `extensions/dist/firefox/manifest.json` (for permanent install in standard Firefox, sign the extension as an unlisted add-on via Mozilla AMO).

## Development & Tests
```powershell
# Frontend typecheck & build
npm run build

# Build & test Chromium + Firefox browser extensions
npm run build:extensions
npm run test:extensions

# Run Rust backend tests (URL matcher, Levenshtein <= 5% tolerance)
cargo test --manifest-path src-tauri/Cargo.toml

# Run desktop app in development mode
npm run tauri dev

# Build standalone Windows installers (.exe / .msi)
npm run tauri build
```
