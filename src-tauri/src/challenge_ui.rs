pub const CHALLENGE_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Type Toll — Unlock Challenge</title>
  <style>
    :root {
      color-scheme: dark;
      --bg: #0b0e17;
      --surface: #131826;
      --surface-2: #1b2236;
      --border: #27314c;
      --text: #eef2ff;
      --muted: #94a3b8;
      --accent: #6366f1;
      --accent-hover: #818cf8;
      --ok: #34d399;
      --err: #fb7185;
      --warn: #fbbf24;
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      min-height: 100vh;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif;
      background: radial-gradient(circle at top, #171d36 0%, var(--bg) 62%);
      color: var(--text);
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 28px 18px;
    }
    .card {
      width: 100%;
      max-width: 780px;
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: 18px;
      padding: 28px 30px;
      box-shadow: 0 24px 60px rgba(0, 0, 0, 0.48);
    }
    .header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      margin-bottom: 18px;
      flex-wrap: wrap;
    }
    .brand {
      display: flex;
      align-items: center;
      gap: 10px;
      font-weight: 700;
      font-size: 18px;
      letter-spacing: -0.02em;
    }
    .badge {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      font-weight: 600;
      padding: 5px 10px;
      border-radius: 999px;
      background: rgba(99, 102, 241, 0.16);
      color: #c7d2fe;
      border: 1px solid rgba(99, 102, 241, 0.35);
    }
    .badge.unlocked {
      background: rgba(52, 211, 153, 0.16);
      color: #a7f3d0;
      border-color: rgba(52, 211, 153, 0.35);
    }
    .target-note {
      font-size: 13px;
      color: var(--muted);
      margin: 0 0 18px 0;
    }
    .target-note strong { color: #e2e8f0; }

    /* MCQ styles */
    .mcq-question {
      font-size: 16.5px;
      font-weight: 600;
      line-height: 1.55;
      color: #f8fafc;
      margin: 0 0 16px 0;
    }
    .mcq-options {
      display: flex;
      flex-direction: column;
      gap: 9px;
      margin-bottom: 16px;
    }
    .mcq-opt {
      display: flex;
      align-items: flex-start;
      gap: 11px;
      width: 100%;
      text-align: left;
      background: var(--surface-2);
      border: 1px solid var(--border);
      color: var(--text);
      border-radius: 11px;
      padding: 12px 14px;
      font-size: 14px;
      line-height: 1.5;
      cursor: pointer;
      transition: all 0.12s ease;
    }
    .mcq-opt:hover:not(:disabled) { border-color: var(--accent); background: #202942; }
    .mcq-opt.selected {
      background: rgba(99, 102, 241, 0.22);
      border-color: var(--accent-hover);
    }
    .mcq-opt.correct {
      background: rgba(52, 211, 153, 0.18);
      border-color: rgba(52, 211, 153, 0.6);
      color: #d1fae5;
    }
    .mcq-opt.wrong {
      background: rgba(251, 113, 133, 0.18);
      border-color: rgba(251, 113, 133, 0.6);
      color: #ffe4e6;
    }
    .mcq-opt:disabled { cursor: default; }
    .opt-letter {
      flex-shrink: 0;
      width: 24px;
      height: 24px;
      border-radius: 7px;
      background: rgba(255, 255, 255, 0.08);
      display: grid;
      place-items: center;
      font-weight: 700;
      font-size: 12px;
      margin-top: 1px;
    }
    .explanation-win {
      background: rgba(52, 211, 153, 0.1);
      border: 1px solid rgba(52, 211, 153, 0.35);
      border-radius: 12px;
      padding: 14px 16px;
      margin-bottom: 16px;
      font-size: 13.5px;
      line-height: 1.6;
      color: #d1fae5;
    }
    .explanation-win strong { display: block; margin-bottom: 5px; color: var(--ok); }

    /* Mode switcher (Type vs Read Aloud — mutually exclusive per challenge) */
    .mode-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      flex-wrap: wrap;
      margin-bottom: 12px;
    }
    .segmented {
      display: inline-flex;
      align-items: center;
      background: #0c101d;
      border: 1px solid var(--border);
      border-radius: 10px;
      padding: 3px;
      gap: 3px;
    }
    .seg-btn {
      background: transparent;
      border: none;
      color: var(--muted);
      font-size: 12.5px;
      font-weight: 600;
      padding: 6px 12px;
      border-radius: 7px;
      cursor: pointer;
      transition: all 0.12s ease;
    }
    .seg-btn:hover:not(:disabled) { color: #fff; }
    .seg-btn.active {
      background: rgba(99, 102, 241, 0.28);
      color: #fff;
    }
    .seg-btn:disabled {
      opacity: 0.38;
      cursor: not-allowed;
    }
    .reset-link {
      background: transparent;
      border: 1px solid var(--border);
      color: var(--muted);
      font-size: 12px;
      font-weight: 600;
      padding: 5px 10px;
      border-radius: 8px;
      cursor: pointer;
    }
    .reset-link:hover { border-color: var(--accent); color: #fff; }

    /* Typing & Reading passage styles */
    .passage-meta {
      display: flex;
      justify-content: space-between;
      align-items: baseline;
      margin-bottom: 8px;
      font-size: 13px;
      color: var(--muted);
      gap: 8px;
      flex-wrap: wrap;
    }
    .passage-title {
      font-weight: 600;
      color: #cbd5e1;
    }
    .passage-box {
      background: var(--surface-2);
      border: 1px solid var(--border);
      border-radius: 12px;
      padding: 18px 20px;
      font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
      font-size: 15px;
      line-height: 1.75;
      white-space: pre-wrap;
      word-break: break-word;
      user-select: none;
      -webkit-user-select: none;
      margin-bottom: 16px;
    }
    .passage-box.read-mode {
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif;
      font-size: 16.5px;
      line-height: 1.85;
    }
    .ch-ok { color: var(--ok); }
    .ch-err { color: #fff; background: rgba(251, 113, 133, 0.45); border-radius: 2px; }
    .ch-cur { border-bottom: 2px solid var(--accent-hover); color: #fff; }
    .ch-rem { color: #94a3b8; }
    .w-active {
      color: #fff;
      background: rgba(99, 102, 241, 0.34);
      border-bottom: 2px solid var(--accent-hover);
      border-radius: 4px;
      padding: 0 2px;
    }
    .w-missed {
      color: #fecdd3;
      text-decoration: underline wavy rgba(251, 113, 133, 0.85);
      text-underline-offset: 4px;
    }

    textarea {
      width: 100%;
      min-height: 130px;
      resize: vertical;
      background: #0d1220;
      color: var(--text);
      border: 1px solid var(--border);
      border-radius: 12px;
      padding: 14px 16px;
      font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
      font-size: 14.5px;
      line-height: 1.65;
      outline: none;
      transition: border-color 0.15s ease;
    }
    textarea:focus { border-color: var(--accent); }

    /* Read-Aloud control box */
    .voice-panel {
      background: #0d1220;
      border: 1px solid var(--border);
      border-radius: 12px;
      padding: 14px 16px;
      display: flex;
      flex-direction: column;
      gap: 12px;
    }
    .voice-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      flex-wrap: wrap;
    }
    .mic-btn {
      background: var(--accent);
      color: #fff;
      border: none;
      border-radius: 10px;
      padding: 10px 18px;
      font-size: 13.5px;
      font-weight: 600;
      cursor: pointer;
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }
    .mic-btn:hover:not(:disabled) { background: var(--accent-hover); }
    .mic-btn.listening {
      background: #e11d48;
    }
    .mic-btn.listening:hover { background: #f43f5e; }
    .mic-btn:disabled { opacity: 0.45; cursor: not-allowed; }
    .mic-select {
      background: var(--surface-2);
      border: 1px solid var(--border);
      color: var(--text);
      border-radius: 9px;
      padding: 8px 10px;
      font-size: 12.5px;
      max-width: 300px;
      outline: none;
    }
    .vu-wrap {
      display: flex;
      align-items: center;
      gap: 10px;
      font-size: 12px;
      color: var(--muted);
    }
    .vu-track {
      flex: 1;
      height: 7px;
      border-radius: 999px;
      background: rgba(148, 163, 184, 0.16);
      overflow: hidden;
    }
    .vu-fill {
      height: 100%;
      width: 0%;
      border-radius: 999px;
      background: linear-gradient(90deg, var(--accent), var(--ok));
      transition: width 0.08s linear;
    }
    .heard-line {
      font-size: 12.5px;
      color: var(--muted);
      min-height: 18px;
    }
    .heard-line strong { color: #cbd5e1; }
    .dl-bar-track {
      width: 100%;
      height: 8px;
      border-radius: 999px;
      background: rgba(148, 163, 184, 0.18);
      overflow: hidden;
    }
    .dl-bar-fill {
      height: 100%;
      width: 0%;
      border-radius: 999px;
      background: var(--accent-hover);
      transition: width 0.2s ease;
    }

    .metrics {
      display: flex;
      flex-wrap: wrap;
      justify-content: space-between;
      gap: 10px;
      margin-top: 10px;
      font-size: 13px;
      color: var(--muted);
    }
    .metric-pill { font-weight: 600; }
    .metric-ok { color: var(--ok); }
    .metric-warn { color: var(--warn); }
    .metric-err { color: var(--err); }

    .section-label {
      font-size: 13px;
      font-weight: 600;
      color: #cbd5e1;
      margin: 18px 0 10px 0;
    }
    .durations {
      display: flex;
      flex-wrap: wrap;
      gap: 8px;
      align-items: center;
    }
    .dur-btn {
      background: var(--surface-2);
      border: 1px solid var(--border);
      color: #cbd5e1;
      border-radius: 9px;
      padding: 8px 13px;
      font-size: 13px;
      font-weight: 500;
      cursor: pointer;
      transition: all 0.12s ease;
    }
    .dur-btn:hover { border-color: var(--accent); color: #fff; }
    .dur-btn.active {
      background: rgba(99, 102, 241, 0.24);
      border-color: var(--accent-hover);
      color: #fff;
    }

    .actions {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      margin-top: 22px;
      flex-wrap: wrap;
    }
    .btn-group {
      display: flex;
      gap: 10px;
      align-items: center;
      flex-wrap: wrap;
    }
    .submit-btn {
      background: var(--accent);
      color: #fff;
      border: none;
      border-radius: 10px;
      padding: 11px 22px;
      font-size: 14px;
      font-weight: 600;
      cursor: pointer;
      transition: background 0.15s ease, opacity 0.15s ease;
    }
    .submit-btn:hover:not(:disabled) { background: var(--accent-hover); }
    .submit-btn:disabled { opacity: 0.45; cursor: not-allowed; }
    .secondary-btn {
      background: var(--surface-2);
      color: #e2e8f0;
      border: 1px solid var(--border);
      border-radius: 10px;
      padding: 10px 18px;
      font-size: 14px;
      font-weight: 600;
      cursor: pointer;
      text-decoration: none;
      display: inline-flex;
      align-items: center;
    }
    .secondary-btn:hover { border-color: var(--accent); color: #fff; }
    .hint { font-size: 12px; color: var(--muted); }
    .feedback {
      margin-top: 14px;
      padding: 12px 14px;
      border-radius: 10px;
      font-size: 13px;
      display: none;
    }
    .feedback.err {
      display: block;
      background: rgba(251, 113, 133, 0.14);
      border: 1px solid rgba(251, 113, 133, 0.35);
      color: #fecdd3;
    }
    .feedback.ok {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      flex-wrap: wrap;
      background: rgba(52, 211, 153, 0.14);
      border: 1px solid rgba(52, 211, 153, 0.35);
      color: #a7f3d0;
    }
  </style>
</head>
<body>
  <main class="card">
    <div class="header">
      <div class="brand">Type Toll</div>
      <span class="badge" id="status-badge">Locked &middot; Max 5 min / chunk</span>
    </div>
    <p class="target-note" id="target-note">Complete a challenge to auto-unlock up to 5 minutes of access. Keep completing challenges to stack +5 min increments.</p>

    <!-- Multiple Choice Section -->
    <div id="mcq-section" style="display:none">
      <div id="mcq-group-badge" style="display:none; font-size:11.5px; font-weight:600; color:#c7d2fe; background:rgba(99,102,241,0.14); border:1px solid rgba(99,102,241,0.3); border-radius:999px; padding:3px 10px; margin-bottom:10px; width:fit-content;"></div>
      <p class="mcq-question" id="mcq-question"></p>
      <div id="mcq-select-hint" style="display:none; font-size:12.5px; font-weight:600; color:#a5b4fc; margin:-8px 0 12px 0;"></div>
      <div class="mcq-options" id="mcq-options"></div>
      <div class="explanation-win" id="mcq-win-box" style="display:none"></div>
    </div>

    <!-- Passage Section (used for Passages AND MC wrong-answer explanation fallback) -->
    <div id="typing-section" style="display:none">
      <div class="mode-bar">
        <div class="segmented" role="tablist" aria-label="Completion mode">
          <button type="button" class="seg-btn active" id="mode-type-btn">Type Passage</button>
          <button type="button" class="seg-btn" id="mode-read-btn">Read Aloud (Local Mic)</button>
        </div>
        <button type="button" class="reset-link" id="reset-mode-btn" style="display:none">Reset progress to switch</button>
      </div>

      <div class="passage-meta">
        <span class="passage-title" id="passage-title">Loading...</span>
        <span id="passage-stats"></span>
      </div>
      <div class="passage-box" id="passage-box" aria-label="Passage text"></div>

      <!-- Typing Input -->
      <div id="type-input-wrap">
        <textarea
          id="typed-input"
          placeholder="Type the text above (paste is disabled — auto-unlocks once full length is typed)..."
          autocomplete="off"
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
        ></textarea>
      </div>

      <!-- Read-Aloud Controls -->
      <div id="voice-panel" class="voice-panel" style="display:none">
        <div id="voice-download-box" style="display:none; flex-direction:column; gap:10px;">
          <div style="font-size:13px; color:#cbd5e1; line-height:1.5;">
            <strong>One-time local English voice bundle (~63 MB)</strong><br />
            Runs 100% offline with dynamic Neural G2P + PanPhon phonetic matching.
          </div>
          <div style="display:flex; align-items:center; gap:10px; flex-wrap:wrap;">
            <button type="button" class="mic-btn" id="voice-download-btn">Download Voice Bundle</button>
            <span id="voice-download-label" style="font-size:12.5px; color:var(--muted);"></span>
          </div>
          <div class="dl-bar-track" id="voice-dl-track" style="display:none">
            <div class="dl-bar-fill" id="voice-dl-fill"></div>
          </div>
        </div>

        <div id="voice-ready-box" style="display:none; flex-direction:column; gap:10px;">
          <div class="voice-row">
            <button type="button" class="mic-btn" id="voice-toggle-btn">Start Reading</button>
            <select id="voice-device-select" class="mic-select" aria-label="Microphone device"></select>
          </div>
          <div class="vu-wrap">
            <span id="voice-mic-label">Mic idle</span>
            <div class="vu-track"><div class="vu-fill" id="voice-vu-fill"></div></div>
          </div>
          <div class="heard-line" id="voice-heard-line">Click <strong>Start Reading</strong> and read the passage aloud from start to finish.</div>
        </div>
      </div>

      <div class="metrics">
        <span id="progress-text">0 / 0 characters</span>
        <span id="accuracy-text" class="metric-pill">Accuracy: —</span>
      </div>
    </div>

    <div id="duration-section">
      <div class="section-label">Time to add (auto-unlocks on completion, max 5 min)</div>
      <div class="durations" id="durations">
        <button type="button" class="dur-btn" data-mins="1">+1 min</button>
        <button type="button" class="dur-btn" data-mins="2">+2 min</button>
        <button type="button" class="dur-btn" data-mins="3">+3 min</button>
        <button type="button" class="dur-btn active" data-mins="5">+5 min</button>
      </div>
    </div>

    <div class="actions">
      <span class="hint" id="hint-text">Auto-unlocks +5 min when finished (or press <strong>Ctrl + Enter</strong>)</span>
      <div class="btn-group">
        <a id="continue-link" class="secondary-btn" style="display:none" href="#">Continue to Site</a>
        <button type="button" class="submit-btn" id="next-btn" style="display:none">Next Challenge (+5 min)</button>
        <button type="button" class="submit-btn" id="submit-btn" disabled>Add +5 min</button>
      </div>
    </div>

    <div class="feedback" id="feedback"></div>
  </main>

  <script>
    const params = new URLSearchParams(window.location.search);
    const rawTarget = params.get("target") || "";
    let safeTarget = "";
    let targetLabel = "";
    try {
      if (rawTarget) {
        const u = new URL(rawTarget);
        if (u.protocol === "http:" || u.protocol === "https:") {
          safeTarget = u.toString();
          targetLabel = u.host + (u.pathname !== "/" ? u.pathname : "");
        }
      }
    } catch {}

    const statusBadge = document.getElementById("status-badge");
    const targetNote = document.getElementById("target-note");
    const mcqSection = document.getElementById("mcq-section");
    const mcqGroupBadge = document.getElementById("mcq-group-badge");
    const mcqQuestion = document.getElementById("mcq-question");
    const mcqSelectHint = document.getElementById("mcq-select-hint");
    const mcqOptions = document.getElementById("mcq-options");
    const mcqWinBox = document.getElementById("mcq-win-box");
    const typingSection = document.getElementById("typing-section");
    const durationSection = document.getElementById("duration-section");
    const passageTitle = document.getElementById("passage-title");
    const passageStats = document.getElementById("passage-stats");
    const passageBox = document.getElementById("passage-box");
    const typeInputWrap = document.getElementById("type-input-wrap");
    const input = document.getElementById("typed-input");
    const modeTypeBtn = document.getElementById("mode-type-btn");
    const modeReadBtn = document.getElementById("mode-read-btn");
    const resetModeBtn = document.getElementById("reset-mode-btn");
    const voicePanel = document.getElementById("voice-panel");
    const voiceDownloadBox = document.getElementById("voice-download-box");
    const voiceDownloadBtn = document.getElementById("voice-download-btn");
    const voiceDownloadLabel = document.getElementById("voice-download-label");
    const voiceDlTrack = document.getElementById("voice-dl-track");
    const voiceDlFill = document.getElementById("voice-dl-fill");
    const voiceReadyBox = document.getElementById("voice-ready-box");
    const voiceToggleBtn = document.getElementById("voice-toggle-btn");
    const voiceDeviceSelect = document.getElementById("voice-device-select");
    const voiceMicLabel = document.getElementById("voice-mic-label");
    const voiceVuFill = document.getElementById("voice-vu-fill");
    const voiceHeardLine = document.getElementById("voice-heard-line");
    const progressText = document.getElementById("progress-text");
    const accuracyText = document.getElementById("accuracy-text");
    const submitBtn = document.getElementById("submit-btn");
    const nextBtn = document.getElementById("next-btn");
    const continueLink = document.getElementById("continue-link");
    const hintText = document.getElementById("hint-text");
    const feedback = document.getElementById("feedback");

    let challengeId = null;
    let mode = "passage"; // "passage" | "mcq" | "mcq-fallback" | "mcq-won"
    let inputMode = "type"; // "type" | "read"
    let targetText = "";
    let maxAllowedErrors = 0;
    let selectedMinutes = 5;
    let requiredCorrectCount = 1;
    let selectedOptionIndices = new Set();
    let remainingSec = null;
    let submitInFlight = false;

    // Voice state
    let voiceWs = null;
    let voiceStatus = null;
    let voiceConfig = { deviceId: "auto", accuracyPercent: 85, preferredMode: "type" };
    let voiceListening = false;
    let voiceStartedForChallenge = false;
    let voiceProgress = null;
    let voiceDeviceLabel = "";

    if (safeTarget) {
      targetNote.innerHTML = `Blocked: <strong>${escapeHtml(targetLabel)}</strong> — answer correctly, type, or read aloud to auto-unlock +5 min.`;
      continueLink.href = safeTarget;
      continueLink.textContent = `Go to ${targetLabel.slice(0, 32)}`;
    }

    function escapeHtml(s) {
      return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
    }

    function formatSecs(sec) {
      const s = Math.max(0, Math.floor(sec));
      const h = Math.floor(s / 3600);
      const m = Math.floor((s % 3600) / 60);
      const r = s % 60;
      if (h > 0) return `${h}h ${m}m ${r}s`;
      if (m > 0) return `${m}m ${r}s`;
      return `${r}s`;
    }

    function updateStatusBadge() {
      if (remainingSec !== null && remainingSec > 0) {
        statusBadge.textContent = `Unlocked \u00B7 ${formatSecs(remainingSec)} banked`;
        statusBadge.className = "badge unlocked";
        if (safeTarget) continueLink.style.display = "inline-flex";
      } else {
        statusBadge.textContent = "Locked \u00B7 Max 5 min / challenge";
        statusBadge.className = "badge";
        continueLink.style.display = "none";
      }
    }

    setInterval(() => {
      if (remainingSec !== null && remainingSec > 0) {
        remainingSec = Math.max(0, remainingSec - 1);
        updateStatusBadge();
      }
    }, 1000);

    function normalize(str) {
      return str
        .trim()
        .replace(/\r\n/g, "\n")
        .replace(/\r/g, "\n")
        .replace(/[\u2018\u2019\u2032]/g, "'")
        .replace(/[\u201C\u201D\u2033]/g, '"')
        .replace(/[\u2013\u2014]/g, "-")
        .replace(/\u00A0/g, " ");
    }

    function levenshtein(a, b) {
      const m = a.length, n = b.length;
      if (m === 0) return n;
      if (n === 0) return m;
      let prev = new Array(n + 1);
      let curr = new Array(n + 1);
      for (let j = 0; j <= n; j++) prev[j] = j;
      for (let i = 1; i <= m; i++) {
        curr[0] = i;
        const ca = a[i - 1];
        for (let j = 1; j <= n; j++) {
          const cost = ca === b[j - 1] ? 0 : 1;
          curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
        }
        [prev, curr] = [curr, prev];
      }
      return prev[n];
    }

    function isModeLocked() {
      if (inputMode === "type") return input.value.length > 0;
      return voiceListening || voiceStartedForChallenge;
    }

    function updateModeUi() {
      const locked = isModeLocked();
      modeTypeBtn.classList.toggle("active", inputMode === "type");
      modeReadBtn.classList.toggle("active", inputMode === "read");
      modeTypeBtn.disabled = locked && inputMode !== "type";
      modeReadBtn.disabled = locked && inputMode !== "read";
      modeTypeBtn.title = modeTypeBtn.disabled ? "Finish or reset this passage to switch modes" : "";
      modeReadBtn.title = modeReadBtn.disabled ? "Finish or reset this passage to switch modes" : "";
      resetModeBtn.style.display = locked ? "inline-flex" : "none";

      passageBox.classList.toggle("read-mode", inputMode === "read");
      typeInputWrap.style.display = inputMode === "type" ? "block" : "none";
      voicePanel.style.display = inputMode === "read" ? "flex" : "none";

      if (mode === "passage" || mode === "mcq-fallback") {
        submitBtn.style.display = inputMode === "type" ? "inline-flex" : "none";
        if (inputMode === "type") {
          passageStats.textContent = `${targetText.length} chars \u2022 max ${maxAllowedErrors} errors`;
          hintText.innerHTML = `Auto-unlocks +${selectedMinutes} min once full length is typed (or press <strong>Ctrl + Enter</strong>)`;
          renderPassage();
        } else {
          const reqAcc = voiceConfig.accuracyPercent || 85;
          passageStats.textContent = `Local English voice \u2022 \u2265 ${reqAcc}% words matched`;
          hintText.textContent = `Read the passage aloud — auto-unlocks +${selectedMinutes} min as soon as you finish.`;
          renderVoicePanel();
          renderVoicePassage();
        }
      }
    }

    function populateDeviceSelect() {
      const devices = (voiceStatus && voiceStatus.devices) || [];
      const selected = (voiceConfig && voiceConfig.deviceId) || "auto";
      voiceDeviceSelect.innerHTML = "";

      const optAuto = document.createElement("option");
      optAuto.value = "auto";
      optAuto.textContent = "Auto (Communications device first)";
      voiceDeviceSelect.appendChild(optAuto);

      const optDef = document.createElement("option");
      optDef.value = "default";
      optDef.textContent = "System Default Microphone";
      voiceDeviceSelect.appendChild(optDef);

      for (const dev of devices) {
        const opt = document.createElement("option");
        opt.value = dev.id;
        const tags = [];
        if (dev.isDefaultCommunications) tags.push("Comm");
        if (dev.isDefaultConsole) tags.push("Default");
        opt.textContent = tags.length ? `${dev.name} [${tags.join(", ")}]` : dev.name;
        voiceDeviceSelect.appendChild(opt);
      }
      voiceDeviceSelect.value = selected;
      if (!voiceDeviceSelect.value) voiceDeviceSelect.value = "auto";
      voiceDeviceSelect.disabled = voiceListening;
    }

    function renderVoicePanel() {
      const model = voiceStatus && voiceStatus.model;
      if (!model || !model.ready) {
        voiceDownloadBox.style.display = "flex";
        voiceReadyBox.style.display = "none";
        const downloading = Boolean(model && model.downloading);
        voiceDownloadBtn.disabled = downloading;
        voiceDownloadBtn.textContent = downloading ? "Downloading..." : "Download Voice Bundle (~63 MB)";
        if (downloading) {
          voiceDlTrack.style.display = "block";
          const pct = Math.round(model.percent || 0);
          voiceDlFill.style.width = `${pct}%`;
          voiceDownloadLabel.textContent = model.phase === "extracting"
            ? "Extracting model files..."
            : `Downloading... ${pct}%`;
        } else if (model && model.error) {
          voiceDlTrack.style.display = "none";
          voiceDownloadLabel.textContent = `Error: ${model.error}`;
        } else {
          voiceDlTrack.style.display = "none";
          voiceDownloadLabel.textContent = "Stored locally in AppData\\TypeToll\\models";
        }
      } else {
        voiceDownloadBox.style.display = "none";
        voiceReadyBox.style.display = "flex";
        populateDeviceSelect();
        voiceToggleBtn.textContent = voiceListening ? "Stop Microphone" : "Start Reading";
        voiceToggleBtn.classList.toggle("listening", voiceListening);
        voiceMicLabel.textContent = voiceListening
          ? (voiceDeviceLabel ? `Listening: ${voiceDeviceLabel}` : "Listening...")
          : "Mic idle";
        if (!voiceListening) {
          voiceVuFill.style.width = "0%";
        }
      }
    }

    function renderVoicePassage() {
      const chars = Array.from(targetText);
      if (!voiceProgress || !voiceProgress.wordSpans || voiceProgress.wordSpans.length === 0) {
        passageBox.innerHTML = `<span class="ch-rem">${escapeHtml(targetText)}</span>`;
        const reqAcc = voiceConfig.accuracyPercent || 85;
        progressText.textContent = "Ready to read aloud";
        accuracyText.textContent = `Forgiving target: \u2265 ${reqAcc}% words matched`;
        accuracyText.className = "metric-pill";
        return;
      }

      const spans = voiceProgress.wordSpans;
      let html = "";
      let cursor = 0;
      for (let i = 0; i < spans.length; i++) {
        const sp = spans[i];
        if (sp.startChar > cursor) {
          const gap = chars.slice(cursor, sp.startChar).join("");
          const prevMatched = i > 0 && spans[i - 1].status === "matched";
          html += `<span class="${prevMatched ? "ch-ok" : "ch-rem"}">${escapeHtml(gap)}</span>`;
        }
        const wordStr = chars.slice(sp.startChar, sp.endChar).join("");
        let cls = "ch-rem";
        if (sp.status === "matched") cls = "ch-ok";
        else if (sp.status === "active") cls = "w-active";
        else if (sp.status === "missed") cls = "w-missed";
        html += `<span class="${cls}">${escapeHtml(wordStr)}</span>`;
        cursor = sp.endChar;
      }
      if (cursor < chars.length) {
        const tail = chars.slice(cursor).join("");
        const lastMatched = spans.length > 0 && spans[spans.length - 1].status === "matched";
        html += `<span class="${lastMatched ? "ch-ok" : "ch-rem"}">${escapeHtml(tail)}</span>`;
      }
      passageBox.innerHTML = html;

      progressText.textContent = `${voiceProgress.matchedWords} / ${voiceProgress.totalWords} words matched`;
      const acc = voiceProgress.accuracyPercent || 0;
      const req = voiceProgress.requiredAccuracyPercent || 85;
      if (voiceProgress.passed) {
        accuracyText.textContent = `Passed! Unlocking +${selectedMinutes} min...`;
        accuracyText.className = "metric-pill metric-ok";
      } else if (voiceProgress.reachedEnd) {
        accuracyText.textContent = `${acc.toFixed(0)}% matched (need ${req}%) — click Reset to try again`;
        accuracyText.className = "metric-pill metric-err";
      } else {
        accuracyText.textContent = `${acc.toFixed(0)}% matched (need \u2265 ${req}%)`;
        accuracyText.className = voiceListening ? "metric-pill metric-warn" : "metric-pill";
      }

      if (voiceProgress.recentHeard) {
        voiceHeardLine.innerHTML = `<strong>Heard:</strong> ${escapeHtml(voiceProgress.recentHeard)}`;
      }
    }

    function updateSubmitLabel() {
      if (mode === "mcq") {
        submitBtn.textContent = `Submit Answer (+${selectedMinutes} min)`;
      } else {
        submitBtn.textContent = `Add +${selectedMinutes} min`;
      }
    }

    function renderPassage() {
      if (inputMode !== "type") {
        renderVoicePassage();
        return;
      }
      const typed = input.value;
      const lockedNow = typed.length > 0;
      modeReadBtn.disabled = lockedNow;
      modeReadBtn.title = lockedNow ? "Finish or reset this passage to switch modes" : "";
      resetModeBtn.style.display = lockedNow ? "inline-flex" : "none";

      let html = "";
      for (let i = 0; i < targetText.length; i++) {
        const ch = escapeHtml(targetText[i]);
        if (i < typed.length) {
          const ok = normalize(typed[i]) === normalize(targetText[i]) || typed[i] === targetText[i];
          html += `<span class="${ok ? "ch-ok" : "ch-err"}">${ch}</span>`;
        } else if (i === typed.length) {
          html += `<span class="ch-cur">${ch}</span>`;
        } else {
          html += `<span class="ch-rem">${ch}</span>`;
        }
      }
      passageBox.innerHTML = html;

      const tLen = targetText.length;
      const curLen = typed.length;
      progressText.textContent = `${curLen} / ${tLen} characters`;

      if (curLen === 0) {
        accuracyText.textContent = `Up to ${maxAllowedErrors} error${maxAllowedErrors === 1 ? "" : "s"} allowed`;
        accuracyText.className = "metric-pill";
        submitBtn.disabled = true;
        return;
      }

      const normTyped = normalize(typed);
      const normTarget = normalize(targetText);
      const dist = levenshtein(normTyped, normTarget);
      const errRate = (dist / Math.max(1, normTarget.length)) * 100;
      const acc = Math.max(0, 100 - errRate);
      const passes = dist * 100 <= normTarget.length * 5;
      const typedFullLength = normTyped.length >= normTarget.length;

      if (passes && typedFullLength) {
        accuracyText.textContent = `Auto-unlocking +${selectedMinutes} min (${acc.toFixed(1)}% accuracy)...`;
        accuracyText.className = "metric-pill metric-ok";
        if (!submitInFlight && challengeId) {
          submitTyping();
        }
      } else if (passes) {
        accuracyText.textContent = `Almost done — finish remaining chars to auto-unlock (${acc.toFixed(1)}%)`;
        accuracyText.className = "metric-pill metric-ok";
      } else if (curLen >= Math.floor(tLen * 0.85)) {
        accuracyText.textContent = `${acc.toFixed(1)}% accuracy (${dist} errors — max ${maxAllowedErrors})`;
        accuracyText.className = "metric-pill metric-err";
      } else {
        accuracyText.textContent = `Keep typing\u2026 (max ${maxAllowedErrors} errors allowed)`;
        accuracyText.className = "metric-pill metric-warn";
      }

      submitBtn.disabled = submitInFlight || curLen < Math.floor(tLen * 0.8);
    }

    async function stopVoiceSession() {
      voiceListening = false;
      voiceVuFill.style.width = "0%";
      renderVoicePanel();
      try {
        await fetch("/api/voice/stop", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ challengeId }),
        });
      } catch {}
    }

    async function startVoiceSession() {
      if (!challengeId) return;
      feedback.className = "feedback";
      voiceToggleBtn.disabled = true;
      try {
        const res = await fetch("/api/voice/start", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            challengeId,
            durationMinutes: selectedMinutes,
          }),
        });
        const data = await res.json();
        if (!res.ok) {
          feedback.textContent = data.error || "Could not start microphone.";
          feedback.className = "feedback err";
          voiceListening = false;
        } else {
          voiceListening = true;
          voiceStartedForChallenge = true;
          voiceDeviceLabel = data.deviceName || "";
          voiceProgress = data.progress || null;
          voiceHeardLine.innerHTML = "Listening — speak naturally at your normal pace...";
          if (voiceWs && voiceWs.readyState === WebSocket.OPEN) {
            voiceWs.send(JSON.stringify({ type: "bind", challengeId }));
          }
          updateModeUi();
        }
      } catch {
        feedback.textContent = "Could not reach Type Toll voice service.";
        feedback.className = "feedback err";
      } finally {
        voiceToggleBtn.disabled = false;
        renderVoicePanel();
      }
    }

    async function switchInputMode(nextMode) {
      if (nextMode === inputMode || isModeLocked()) return;
      inputMode = nextMode;
      updateModeUi();
      if (inputMode === "type") input.focus();
      try {
        await fetch("/api/voice/config", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ preferredMode: nextMode }),
        });
      } catch {}
    }

    modeTypeBtn.addEventListener("click", () => switchInputMode("type"));
    modeReadBtn.addEventListener("click", () => switchInputMode("read"));

    resetModeBtn.addEventListener("click", async () => {
      await stopVoiceSession();
      input.value = "";
      voiceStartedForChallenge = false;
      voiceProgress = null;
      voiceHeardLine.innerHTML = "Click <strong>Start Reading</strong> and read the passage aloud from start to finish.";
      feedback.className = "feedback";
      updateModeUi();
    });

    voiceToggleBtn.addEventListener("click", () => {
      if (voiceListening) stopVoiceSession();
      else startVoiceSession();
    });

    voiceDownloadBtn.addEventListener("click", async () => {
      feedback.className = "feedback";
      try {
        const res = await fetch("/api/voice/download", { method: "POST" });
        const model = await res.json();
        if (voiceStatus) voiceStatus.model = model;
        else voiceStatus = { model, devices: [] };
        renderVoicePanel();
      } catch {
        feedback.textContent = "Could not start voice model download.";
        feedback.className = "feedback err";
      }
    });

    voiceDeviceSelect.addEventListener("change", async () => {
      const deviceId = voiceDeviceSelect.value;
      voiceConfig.deviceId = deviceId;
      try {
        await fetch("/api/voice/config", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ deviceId }),
        });
      } catch {}
    });

    function connectVoiceWs() {
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      const ws = new WebSocket(`${proto}//${window.location.host}/ws/voice`);
      voiceWs = ws;

      ws.onmessage = async (ev) => {
        let msg;
        try { msg = JSON.parse(ev.data); } catch { return; }

        if (msg.type === "init") {
          voiceStatus = msg.status;
          if (msg.voiceConfig) {
            voiceConfig = msg.voiceConfig;
            if (!isModeLocked() && (voiceConfig.preferredMode === "read" || voiceConfig.preferredMode === "type")) {
              inputMode = voiceConfig.preferredMode;
            }
          }
          if (mode === "passage" || mode === "mcq-fallback") updateModeUi();
          return;
        }

        if (msg.type === "modelStatus") {
          if (!voiceStatus) voiceStatus = { model: msg.status, devices: [] };
          else voiceStatus.model = msg.status;
          renderVoicePanel();
          return;
        }

        if (msg.challengeId && msg.challengeId !== challengeId) return;

        if (msg.type === "sessionStarted") {
          voiceListening = true;
          voiceStartedForChallenge = true;
          voiceDeviceLabel = msg.deviceName || "";
          voiceProgress = msg.progress;
          updateModeUi();
        } else if (msg.type === "progress") {
          voiceProgress = msg.progress;
          const pct = Math.min(100, Math.round((msg.level || 0) * 100));
          voiceVuFill.style.width = `${pct}%`;
          renderVoicePassage();
        } else if (msg.type === "autoUnlocked") {
          voiceListening = false;
          voiceStartedForChallenge = false;
          voiceProgress = msg.progress;
          voiceVuFill.style.width = "0%";
          renderVoicePassage();
          remainingSec = msg.remainingSeconds ?? selectedMinutes * 60;
          updateStatusBadge();
          const summary = `Read-Aloud passed! Auto-unlocked +${msg.addedMinutes} min (Total banked: ${formatSecs(remainingSec)}).`;
          feedback.innerHTML = `<span>${escapeHtml(summary)} Complete the next challenge below to stack more, or continue.</span>`;
          feedback.className = "feedback ok";
          await loadChallenge(true);
        } else if (msg.type === "sessionStopped") {
          voiceListening = false;
          voiceVuFill.style.width = "0%";
          renderVoicePanel();
        } else if (msg.type === "error") {
          voiceListening = false;
          voiceVuFill.style.width = "0%";
          feedback.textContent = msg.message || "Voice recognition error.";
          feedback.className = "feedback err";
          renderVoicePanel();
        }
      };

      ws.onclose = () => {
        setTimeout(() => {
          if (voiceWs === ws) connectVoiceWs();
        }, 2000);
      };
    }

    window.addEventListener("beforeunload", () => {
      if (voiceListening && challengeId) {
        navigator.sendBeacon("/api/voice/stop", JSON.stringify({ challengeId }));
      }
    });

    passageBox.addEventListener("copy", (e) => e.preventDefault());
    passageBox.addEventListener("cut", (e) => e.preventDefault());
    passageBox.addEventListener("contextmenu", (e) => e.preventDefault());
    input.addEventListener("paste", (e) => e.preventDefault());
    input.addEventListener("drop", (e) => e.preventDefault());
    input.addEventListener("input", renderPassage);
    input.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && !submitBtn.disabled) {
        handleSubmit();
      }
    });

    document.querySelectorAll(".dur-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        document.querySelectorAll(".dur-btn").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
        selectedMinutes = Math.min(5, Math.max(1, parseInt(btn.dataset.mins, 10) || 5));
        updateSubmitLabel();
        if (mode === "passage" || mode === "mcq-fallback") updateModeUi();
      });
    });

    async function handleSubmit() {
      if (!challengeId) return;
      if (mode === "mcq") {
        await submitMcqAnswer();
      } else if ((mode === "passage" || mode === "mcq-fallback") && inputMode === "type") {
        await submitTyping();
      }
    }

    function updateMcqSelectionUi() {
      mcqOptions.querySelectorAll(".mcq-opt").forEach((b, i) => {
        b.classList.toggle("selected", selectedOptionIndices.has(i));
      });
      if (requiredCorrectCount > 1) {
        mcqSelectHint.style.display = "block";
        mcqSelectHint.textContent = `Select ${requiredCorrectCount} answers (${selectedOptionIndices.size} / ${requiredCorrectCount} selected)`;
        submitBtn.disabled = selectedOptionIndices.size !== requiredCorrectCount;
      } else {
        mcqSelectHint.style.display = "none";
        submitBtn.disabled = selectedOptionIndices.size === 0;
      }
    }

    async function submitMcqAnswer() {
      if (selectedOptionIndices.size === 0) return;
      submitBtn.disabled = true;
      feedback.className = "feedback";
      try {
        const res = await fetch("/api/mcq-answer", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            challengeId,
            selectedIndices: Array.from(selectedOptionIndices),
            durationMinutes: selectedMinutes,
          }),
        });
        const data = await res.json();
        if (!res.ok) {
          const errText = data.error || "Unable to submit answer.";
          feedback.textContent = errText;
          feedback.className = "feedback err";
          if (/already answered incorrectly|already completed|no longer active/i.test(errText)) {
            await loadChallenge(true);
            return;
          }
          submitBtn.disabled = false;
          return;
        }

        const correctSet = new Set(data.correctIndices || []);
        const optBtns = mcqOptions.querySelectorAll(".mcq-opt");
        optBtns.forEach((b, idx) => {
          b.disabled = true;
          b.classList.remove("selected");
          if (correctSet.has(idx)) b.classList.add("correct");
          else if (selectedOptionIndices.has(idx) && !data.correct) b.classList.add("wrong");
        });

        if (data.correct) {
          mode = "mcq-won";
          remainingSec = data.remainingSeconds ?? selectedMinutes * 60;
          updateStatusBadge();
          mcqWinBox.innerHTML = `<strong>Correct! Added +${data.addedMinutes} min (Total banked: ${formatSecs(remainingSec)})</strong>${escapeHtml(data.explanation)}`;
          mcqWinBox.style.display = "block";
          submitBtn.style.display = "none";
          durationSection.style.display = "none";
          nextBtn.style.display = "inline-flex";
          hintText.textContent = "Nice! Continue to your site or take another challenge to bank +5 min.";
        } else {
          mode = "mcq-fallback";
          targetText = data.explanation;
          maxAllowedErrors = data.maxAllowedErrors;
          voiceListening = false;
          voiceStartedForChallenge = false;
          voiceProgress = null;
          passageTitle.textContent = "Incorrect — Type or read the explanation aloud to earn your time";
          typingSection.style.display = "block";
          input.value = "";
          input.disabled = false;
          updateSubmitLabel();
          updateModeUi();
          if (inputMode === "type") input.focus();
        }
      } catch {
        feedback.textContent = "Could not reach Type Toll desktop app.";
        feedback.className = "feedback err";
        submitBtn.disabled = false;
      }
    }

    async function submitTyping() {
      if (submitInFlight) return;
      submitInFlight = true;
      submitBtn.disabled = true;
      feedback.className = "feedback";
      try {
        const res = await fetch("/api/unlock", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            challengeId,
            typedText: input.value,
            durationMinutes: selectedMinutes,
          }),
        });
        const data = await res.json();
        if (!res.ok) {
          const errText = data.error || "Unable to verify text.";
          feedback.textContent = errText;
          feedback.className = "feedback err";
          if (/already completed|no longer active/i.test(errText)) {
            await loadChallenge(true);
            return;
          }
          submitBtn.disabled = false;
          return;
        }
        if (data.unlocked) {
          remainingSec = data.remainingSeconds ?? selectedMinutes * 60;
          updateStatusBadge();
          const summary = `Auto-unlocked +${data.addedMinutes} min! Total banked: ${formatSecs(remainingSec)}.`;
          feedback.innerHTML = `<span>${escapeHtml(summary)} Complete the next challenge below to bank more, or continue.</span>`;
          feedback.className = "feedback ok";
          input.value = "";
          await loadChallenge(true);
        } else {
          const ev = data.evaluation;
          feedback.textContent = `Too many errors (${ev.distance} errors, ${ev.errorRatePercent.toFixed(1)}% error rate). Max allowed is ${ev.maxAllowedErrors} errors (5%). Fix typos and try again.`;
          feedback.className = "feedback err";
          submitBtn.disabled = false;
        }
      } catch {
        feedback.textContent = "Could not reach Type Toll desktop app.";
        feedback.className = "feedback err";
        submitBtn.disabled = false;
      } finally {
        submitInFlight = false;
      }
    }

    submitBtn.addEventListener("click", handleSubmit);
    nextBtn.addEventListener("click", () => loadChallenge(false));

    async function loadChallenge(keepFeedback) {
      if (voiceListening) await stopVoiceSession();
      voiceListening = false;
      voiceStartedForChallenge = false;
      voiceProgress = null;
      voiceHeardLine.innerHTML = "Click <strong>Start Reading</strong> and read the passage aloud from start to finish.";

      try {
        const res = await fetch("/api/challenge");
        const data = await res.json();
        if (!res.ok) {
          mcqSection.style.display = "none";
          typingSection.style.display = "block";
          passageTitle.textContent = "Setup Required";
          passageBox.textContent = data.error || "Add a passage or MC question in Type Toll first.";
          input.disabled = true;
          return;
        }

        challengeId = data.challengeId;
        remainingSec = data.currentlyUnlocked ? (data.remainingSeconds ?? 0) : null;
        updateStatusBadge();
        nextBtn.style.display = "none";
        submitBtn.style.display = "inline-flex";
        durationSection.style.display = "block";
        mcqWinBox.style.display = "none";
        if (!keepFeedback) feedback.className = "feedback";

        if (data.kind === "mcq") {
          requiredCorrectCount = Math.max(1, data.correctCount || 1);
          selectedOptionIndices = new Set(data.selectedIndices || []);
          mcqSection.style.display = "block";
          if (data.groupLabel) {
            mcqGroupBadge.textContent = data.groupLabel;
            mcqGroupBadge.style.display = "inline-flex";
          } else {
            mcqGroupBadge.style.display = "none";
          }
          mcqQuestion.textContent = data.question;
          mcqOptions.innerHTML = "";
          const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
          const alreadyWrong = Boolean(data.answeredWrong && data.explanation);
          const correctSet = new Set(data.correctIndices || []);
          data.options.forEach((optText, idx) => {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "mcq-opt";
            btn.innerHTML = `<span class="opt-letter">${letters[idx] || idx + 1}</span><span>${escapeHtml(optText)}</span>`;
            if (alreadyWrong) {
              btn.disabled = true;
              if (correctSet.has(idx)) btn.classList.add("correct");
              else if (selectedOptionIndices.has(idx)) btn.classList.add("wrong");
            } else {
              btn.addEventListener("click", () => {
                if (mode !== "mcq") return;
                if (requiredCorrectCount > 1) {
                  if (selectedOptionIndices.has(idx)) {
                    selectedOptionIndices.delete(idx);
                  } else if (selectedOptionIndices.size < requiredCorrectCount) {
                    selectedOptionIndices.add(idx);
                  }
                } else {
                  selectedOptionIndices = new Set([idx]);
                }
                updateMcqSelectionUi();
              });
            }
            mcqOptions.appendChild(btn);
          });

          if (alreadyWrong) {
            mode = "mcq-fallback";
            mcqSelectHint.style.display = "none";
            targetText = data.explanation;
            maxAllowedErrors = data.maxAllowedErrors ?? Math.floor((targetText.length * 5) / 100);
            passageTitle.textContent = "Incorrect — Type or read the explanation aloud to earn your time";
            typingSection.style.display = "block";
            input.value = "";
            input.disabled = false;
            updateSubmitLabel();
            updateModeUi();
            if (inputMode === "type") input.focus();
          } else {
            mode = "mcq";
            typingSection.style.display = "none";
            updateMcqSelectionUi();
            hintText.textContent =
              requiredCorrectCount > 1
                ? `Pick all ${requiredCorrectCount} correct answers for instant +5 min, or type/read the explanation if wrong.`
                : "Answer correctly for instant +5 min, or type/read the explanation if wrong.";
            updateSubmitLabel();
          }
        } else {
          mode = "passage";
          mcqSection.style.display = "none";
          typingSection.style.display = "block";
          targetText = data.passageText;
          maxAllowedErrors = data.maxAllowedErrors;
          passageTitle.textContent = data.passageTitle;
          input.value = "";
          input.disabled = false;
          updateSubmitLabel();
          updateModeUi();
          if (inputMode === "type") input.focus();
        }
      } catch {
        mcqSection.style.display = "none";
        typingSection.style.display = "block";
        passageTitle.textContent = "Connection Error";
        passageBox.textContent = "Unable to connect to Type Toll.";
      }
    }

    connectVoiceWs();
    loadChallenge(false);
  </script>
</body>
</html>
"##;
