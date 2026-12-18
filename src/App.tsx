import { useCallback, useEffect, useState } from "react";
import {
  Shield,
  BookOpen,
  ListChecks,
  BarChart3,
  Globe,
  Settings,
  Lock,
  Unlock,
  Plus,
  Trash2,
  Pencil,
  CheckCircle2,
  AlertTriangle,
  Mic,
  MicOff,
  Download,
  RefreshCw,
} from "lucide-react";
import { api } from "./api";
import type { AppSnapshot, Passage, VoiceStatusSnapshot } from "./types";
import { UnlockModal } from "./components/UnlockModal";
import { StatsDashboard } from "./components/StatsDashboard";

type Tab = "sites" | "passages" | "mcq" | "stats" | "browsers" | "settings";

const QUICK_SITES = [
  "youtube.com/shorts",
  "youtube.com",
  "reddit.com",
  "x.com",
  "instagram.com",
  "tiktok.com",
  "twitch.tv",
];

function formatRemaining(seconds: number | null, unlimited: boolean): string {
  if (unlimited) return "Unlimited (until locked or sleep)";
  if (seconds === null) return "";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  if (h > 0) return `${h}h ${m}m ${s}s remaining`;
  if (m > 0) return `${m}m ${s}s remaining`;
  return `${s}s remaining`;
}

function describeRule(host: string, pathPrefix: string | null): string {
  if (!pathPrefix) {
    return `Blocks ${host}, all subdomains, and all paths`;
  }
  return `Blocks ${host}${pathPrefix} and *.${host}${pathPrefix} only`;
}

interface BatchSummary {
  id: string;
  label: string;
  count: number;
}

function summarizeBatches<T extends { batchId?: string | null; batchLabel?: string | null }>(
  items: T[]
): BatchSummary[] {
  const map = new Map<string, BatchSummary>();
  for (const item of items) {
    if (!item.batchId) continue;
    const existing = map.get(item.batchId);
    if (existing) {
      existing.count += 1;
    } else {
      map.set(item.batchId, {
        id: item.batchId,
        label: item.batchLabel || "Bulk import",
        count: 1,
      });
    }
  }
  return Array.from(map.values());
}

export function App() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [tab, setTab] = useState<Tab>("sites");
  const [siteInput, setSiteInput] = useState("");
  const [siteBatchLabel, setSiteBatchLabel] = useState("");
  const [passageMode, setPassageMode] = useState<"single" | "bulk">("single");
  const [passageTitle, setPassageTitle] = useState("");
  const [passageText, setPassageText] = useState("");
  const [bulkPassagesText, setBulkPassagesText] = useState("");
  const [passageBatchLabel, setPassageBatchLabel] = useState("");
  const [editingPassage, setEditingPassage] = useState<Passage | null>(null);
  const [mcqMode, setMcqMode] = useState<"bulk" | "single">("bulk");
  const [bulkMcqText, setBulkMcqText] = useState("");
  const [mcqBatchLabel, setMcqBatchLabel] = useState("");
  const [mcqSingleGroup, setMcqSingleGroup] = useState("");
  const [mcqQuestionInput, setMcqQuestionInput] = useState("");
  const [mcqOptionsInput, setMcqOptionsInput] = useState<{ text: string; correct: boolean }[]>([
    { text: "", correct: true },
    { text: "", correct: false },
    { text: "", correct: false },
    { text: "", correct: false },
  ]);
  const [mcqExplanationInput, setMcqExplanationInput] = useState("");
  const [confirmClear, setConfirmClear] = useState<string | null>(null);
  const [showUnlockModal, setShowUnlockModal] = useState(false);
  const [voiceStatus, setVoiceStatus] = useState<VoiceStatusSnapshot | null>(null);
  const [micTesting, setMicTesting] = useState(false);
  const [micTestDevice, setMicTestDevice] = useState("");
  const [micTestLevel, setMicTestLevel] = useState(0);
  const [toast, setToast] = useState<{ kind: "ok" | "error"; text: string } | null>(
    null
  );
  const [nowMs, setNowMs] = useState(Date.now());

  const notify = useCallback((kind: "ok" | "error", text: string) => {
    setToast({ kind, text });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 3400);
    return () => clearTimeout(t);
  }, [toast]);

  const refresh = useCallback(async () => {
    try {
      const snap = await api.getSnapshot();
      setSnapshot(snap);
    } catch (err) {
      notify("error", String(err));
    }
  }, [notify]);

  useEffect(() => {
    refresh();
    const unlistenPromise = api.onStateChanged(() => {
      refresh();
    });
    const unlistenVoicePromise = api.onVoiceEvent((ev) => {
      if (ev.type === "modelStatus") {
        setVoiceStatus((prev) =>
          prev
            ? { ...prev, model: ev.status }
            : {
                model: ev.status,
                devices: [],
                activeChallengeId: null,
                activeDeviceName: null,
                micTestActive: false,
              }
        );
      } else if (ev.type === "micTestLevel") {
        setMicTestDevice(ev.deviceName);
        setMicTestLevel(ev.level);
      }
    });
    const poll = setInterval(() => {
      setNowMs(Date.now());
      refresh();
    }, 2000);
    return () => {
      clearInterval(poll);
      unlistenPromise.then((fn) => fn());
      unlistenVoicePromise.then((fn) => fn());
    };
  }, [refresh]);

  const refreshVoiceStatus = useCallback(async () => {
    try {
      const st = await api.getVoiceStatus();
      setVoiceStatus(st);
      setMicTesting(st.micTestActive);
    } catch {}
  }, []);

  useEffect(() => {
    if (tab === "settings") {
      refreshVoiceStatus();
    } else if (micTesting) {
      api.stopMicTest().catch(() => {});
      setMicTesting(false);
      setMicTestLevel(0);
    }
  }, [tab, micTesting, refreshVoiceStatus]);

  if (!snapshot) {
    return (
      <div style={{ display: "grid", placeItems: "center", height: "100vh", color: "#94a3b8" }}>
        Loading Type Toll...
      </div>
    );
  }

  const canRelax = !snapshot.onboardingComplete || !snapshot.locked;
  const connectedCount = snapshot.connectedBrowsers.filter((b) => b.connected).length;
  const siteBatches = summarizeBatches(snapshot.blockedSites);
  const passageBatches = summarizeBatches(snapshot.passages);
  const mcqBatches = summarizeBatches(snapshot.mcqQuestions);
  const existingMcqGroups = Array.from(
    new Set(
      snapshot.mcqQuestions
        .map((q) => q.batchLabel?.trim())
        .filter((s): s is string => Boolean(s))
    )
  ).sort((a, b) => a.localeCompare(b));
  const statsSummary = snapshot.mcqStatsSummary;
  const overallAccBadge =
    statsSummary.totalAttempts > 0
      ? `${Math.round((statsSummary.totalCorrect / statsSummary.totalAttempts) * 100)}%`
      : null;
  const liveRemainingSeconds =
    !snapshot.locked && snapshot.unlockedUntilMs
      ? Math.max(0, Math.floor((snapshot.unlockedUntilMs - nowMs) / 1000))
      : snapshot.remainingSeconds;

  const handleAddSite = async (pattern?: string) => {
    const value = (pattern ?? siteInput).trim();
    if (!value) return;
    try {
      if (pattern) {
        const added = await api.addBlockedSite(value);
        notify("ok", `Added ${added.pattern}`);
        refresh();
        return;
      }

      const res = await api.addBlockedSitesBulk(value, siteBatchLabel);
      if (res.added.length > 0) {
        setSiteInput("");
        setSiteBatchLabel("");
        const parts: string[] = [
          `Added ${res.added.length} site${res.added.length === 1 ? "" : "s"}`,
        ];
        if (res.skippedDuplicates.length > 0) {
          parts.push(`${res.skippedDuplicates.length} already blocked`);
        }
        if (res.errors.length > 0) {
          parts.push(`${res.errors.length} invalid`);
        }
        notify("ok", parts.join(" • "));
        refresh();
      } else if (res.errors.length > 0) {
        notify("error", res.errors[0]);
      } else if (res.skippedDuplicates.length > 0) {
        setSiteInput("");
        notify("error", "All entered sites are already on your blocklist");
      }
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveSite = async (id: string, pattern: string) => {
    try {
      await api.removeBlockedSite(id);
      notify("ok", `Removed ${pattern}`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveSiteBatch = async (batch: BatchSummary) => {
    try {
      const removed = await api.removeBlockedSiteBatch(batch.id);
      notify("ok", `Deleted batch "${batch.label}" (${removed} site${removed === 1 ? "" : "s"})`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveAllSites = async () => {
    if (confirmClear !== "sites") {
      setConfirmClear("sites");
      return;
    }
    setConfirmClear(null);
    try {
      const removed = await api.removeAllBlockedSites();
      notify("ok", `Cleared ${removed} blocked site${removed === 1 ? "" : "s"}`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleSavePassage = async () => {
    try {
      if (editingPassage) {
        await api.updatePassage(editingPassage.id, passageTitle, passageText);
        notify("ok", "Updated passage");
        setEditingPassage(null);
      } else {
        await api.addPassage(passageTitle, passageText);
        notify("ok", "Added passage");
      }
      setPassageTitle("");
      setPassageText("");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleBulkImportPassages = async () => {
    if (!bulkPassagesText.trim()) return;
    try {
      const res = await api.addPassagesBulk(bulkPassagesText, passageBatchLabel);
      if (res.addedCount > 0) {
        setBulkPassagesText("");
        setPassageBatchLabel("");
        const parts: string[] = [
          `Imported ${res.addedCount} passage${res.addedCount === 1 ? "" : "s"}`,
        ];
        if (res.skippedDuplicates > 0) {
          parts.push(`${res.skippedDuplicates} duplicate${res.skippedDuplicates === 1 ? "" : "s"} skipped`);
        }
        if (res.skippedTooShort > 0) {
          parts.push(`${res.skippedTooShort} too short (<20 chars)`);
        }
        notify("ok", parts.join(" • "));
        refresh();
      } else {
        const reason =
          res.skippedTooShort > 0
            ? "All lines were shorter than 20 characters."
            : "All pasted passages already exist.";
        notify("error", reason);
      }
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemovePassage = async (id: string) => {
    try {
      await api.removePassage(id);
      notify("ok", "Removed passage");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemovePassageBatch = async (batch: BatchSummary) => {
    try {
      const removed = await api.removePassageBatch(batch.id);
      notify("ok", `Deleted batch "${batch.label}" (${removed} passage${removed === 1 ? "" : "s"})`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveAllPassages = async () => {
    if (confirmClear !== "passages") {
      setConfirmClear("passages");
      return;
    }
    setConfirmClear(null);
    try {
      const removed = await api.removeAllPassages();
      notify("ok", `Deleted all ${removed} passage${removed === 1 ? "" : "s"}`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleBulkImportMcq = async () => {
    if (!bulkMcqText.trim()) return;
    try {
      const res = await api.addMcqQuestionsBulk(bulkMcqText, mcqBatchLabel);
      if (res.addedCount > 0) {
        setBulkMcqText("");
        setMcqBatchLabel("");
        const parts: string[] = [
          `Imported ${res.addedCount} MC question${res.addedCount === 1 ? "" : "s"}`,
        ];
        if (res.skippedDuplicates > 0) {
          parts.push(`${res.skippedDuplicates} duplicate${res.skippedDuplicates === 1 ? "" : "s"} skipped`);
        }
        if (res.errors.length > 0) {
          parts.push(`${res.errors.length} invalid line${res.errors.length === 1 ? "" : "s"}`);
        }
        notify("ok", parts.join(" • "));
        refresh();
      } else if (res.errors.length > 0) {
        notify("error", res.errors[0]);
      } else {
        notify("error", "All pasted MC questions already exist.");
      }
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleAddSingleMcq = async () => {
    const cleaned = mcqOptionsInput
      .map((opt) => ({ text: opt.text.trim(), correct: opt.correct }))
      .filter((o) => o.text.length > 0);
    try {
      await api.addMcqQuestion(
        mcqQuestionInput,
        cleaned,
        mcqExplanationInput,
        mcqSingleGroup
      );
      setMcqQuestionInput("");
      setMcqOptionsInput([
        { text: "", correct: true },
        { text: "", correct: false },
        { text: "", correct: false },
        { text: "", correct: false },
      ]);
      setMcqExplanationInput("");
      notify("ok", "Added MC question");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveMcq = async (id: string) => {
    try {
      await api.removeMcqQuestion(id);
      notify("ok", "Removed MC question");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveMcqBatch = async (batch: BatchSummary) => {
    try {
      const removed = await api.removeMcqBatch(batch.id);
      notify("ok", `Deleted batch "${batch.label}" (${removed} question${removed === 1 ? "" : "s"})`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRemoveAllMcqs = async () => {
    if (confirmClear !== "mcq") {
      setConfirmClear("mcq");
      return;
    }
    setConfirmClear(null);
    try {
      const removed = await api.removeAllMcqQuestions();
      notify("ok", `Deleted all ${removed} MC question${removed === 1 ? "" : "s"}`);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleToggleBrowser = async (browserId: string, enabled: boolean) => {
    try {
      await api.setBrowserWatched(browserId, enabled);
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleToggleAutostart = async (enabled: boolean) => {
    try {
      await api.setAutostart(enabled);
      notify("ok", enabled ? "Launch on login enabled" : "Launch on login disabled");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleCompleteOnboarding = async () => {
    try {
      await api.completeOnboarding();
      notify("ok", "Protection activated — watchdog is now monitoring browsers");
      refresh();
    } catch (err) {
      notify("error", String(err));
    }
  };

  return (
    <div className="layout">
      <aside className="sidebar">
        <div className="brand-row">
          <div className="brand-badge">T</div>
          <div>
            <div className="brand-title">Type Toll</div>
            <div className="brand-sub">Typing-Friction Blocker</div>
          </div>
        </div>

        <button
          className={`nav-btn ${tab === "sites" ? "active" : ""}`}
          onClick={() => setTab("sites")}
        >
          <span className="nav-left">
            <Shield size={16} /> Blocked Sites
          </span>
          <span className="nav-count">{snapshot.blockedSites.length}</span>
        </button>

        <button
          className={`nav-btn ${tab === "passages" ? "active" : ""}`}
          onClick={() => setTab("passages")}
        >
          <span className="nav-left">
            <BookOpen size={16} /> Passages
          </span>
          <span className="nav-count">{snapshot.passages.length}</span>
        </button>

        <button
          className={`nav-btn ${tab === "mcq" ? "active" : ""}`}
          onClick={() => setTab("mcq")}
        >
          <span className="nav-left">
            <ListChecks size={16} /> MC Questions
          </span>
          <span className="nav-count">{snapshot.mcqQuestions.length}</span>
        </button>

        <button
          className={`nav-btn ${tab === "stats" ? "active" : ""}`}
          onClick={() => setTab("stats")}
        >
          <span className="nav-left">
            <BarChart3 size={16} /> Statistics
          </span>
          {overallAccBadge && <span className="nav-count">{overallAccBadge}</span>}
        </button>

        <button
          className={`nav-btn ${tab === "browsers" ? "active" : ""}`}
          onClick={() => setTab("browsers")}
        >
          <span className="nav-left">
            <Globe size={16} /> Browsers
          </span>
          <span className="nav-count">{connectedCount} live</span>
        </button>

        <button
          className={`nav-btn ${tab === "settings" ? "active" : ""}`}
          onClick={() => setTab("settings")}
        >
          <span className="nav-left">
            <Settings size={16} /> Settings
          </span>
        </button>

        <div className="sidebar-footer">
          <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
            <span className={`dot ${snapshot.watchdogActive ? "ok" : "off"}`} />
            <span>
              Watchdog: {snapshot.watchdogActive ? "Enforcing" : snapshot.onboardingComplete ? "Paused (Unlocked)" : "Setup Mode"}
            </span>
          </div>
          <div>Local server: 127.0.0.1:{snapshot.serverPort}</div>
        </div>
      </aside>

      <div className="main-area">
        <header className="topbar">
          <div className="status-group">
            <span className={`status-pill ${snapshot.locked ? "locked" : "unlocked"}`}>
              {snapshot.locked ? <Lock size={13} /> : <Unlock size={13} />}
              {snapshot.locked ? "LOCKED" : "UNLOCKED"}
            </span>
            <span className="status-detail">
              {snapshot.locked
                ? "Stricter changes only — unlock to remove sites or passages"
                : formatRemaining(liveRemainingSeconds, snapshot.unlimited)}
            </span>
          </div>

          <div style={{ display: "flex", gap: 8 }}>
            {snapshot.locked ? (
              <button
                className="btn btn-primary"
                onClick={() => setShowUnlockModal(true)}
                disabled={snapshot.passages.length + snapshot.mcqQuestions.length === 0}
              >
                <Unlock size={15} /> Unlock (+5 min)
              </button>
            ) : (
              <>
                <button
                  className="btn btn-primary"
                  onClick={() => setShowUnlockModal(true)}
                  disabled={snapshot.passages.length + snapshot.mcqQuestions.length === 0}
                >
                  <Plus size={15} /> Add +5 min
                </button>
                <button
                  className="btn btn-danger"
                  onClick={() => {
                    api.lockNow().then(() => {
                      notify("ok", "Locked immediately");
                      refresh();
                    });
                  }}
                >
                  <Lock size={15} /> Lock Now
                </button>
              </>
            )}
          </div>
        </header>

        <main className="content">
          {!snapshot.onboardingComplete && (
            <div className="onboarding-banner">
              <div>
                <h3>First-Time Setup — Watchdog Paused</h3>
                <p>
                  Add your blocked sites, customize your passages, and install the Type Toll
                  extension in your browser(s). Once ready, activate protection to enable
                  cross-browser watchdog enforcement.
                </p>
              </div>
              <button className="btn btn-primary" onClick={handleCompleteOnboarding}>
                <CheckCircle2 size={16} /> Activate Protection
              </button>
            </div>
          )}

          {!snapshot.serverListening && (
            <div
              className="onboarding-banner"
              style={{
                borderColor: "rgba(251, 191, 36, 0.45)",
                background: "rgba(251, 191, 36, 0.08)",
              }}
            >
              <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
                <AlertTriangle size={18} color="#fbbf24" style={{ flexShrink: 0, marginTop: 2 }} />
                <div>
                  <h3>Local Extension Server Offline — Watchdog Paused</h3>
                  <p>
                    {snapshot.serverError
                      ? `${snapshot.serverError}. Retrying automatically — browser termination is paused until extensions can connect.`
                      : `Starting local server on 127.0.0.1:${snapshot.serverPort}... Browser termination is paused until the server is ready.`}
                  </p>
                </div>
              </div>
            </div>
          )}

          {tab === "sites" && (
            <section>
              <div className="panel-header">
                <div>
                  <h1>Blocked Sites</h1>
                  <p>
                    Add domains or paths. Domain rules block all subdomains &amp; paths;
                    path rules (e.g. <code>youtube.com/shorts</code>) match that path across all subdomains.
                  </p>
                </div>
                {snapshot.blockedSites.length > 0 && (
                  <button
                    className="btn btn-danger"
                    disabled={!canRelax}
                    title={canRelax ? "Clear all blocked sites" : "Unlock Type Toll first"}
                    onClick={handleRemoveAllSites}
                  >
                    <Trash2 size={14} />
                    {confirmClear === "sites" ? "Confirm Clear All?" : "Clear All"}
                  </button>
                )}
              </div>

              <div className="card">
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <div className="input-row" style={{ alignItems: "flex-start" }}>
                    <textarea
                      className="textarea"
                      rows={2}
                      style={{ minHeight: 54, resize: "vertical" }}
                      value={siteInput}
                      onChange={(e) => setSiteInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey && !siteInput.includes("\n")) {
                          e.preventDefault();
                          handleAddSite();
                        }
                      }}
                      placeholder="Enter one or paste a list of sites (one per line or comma-separated), e.g. youtube.com/shorts, reddit.com"
                    />
                    <button className="btn btn-primary" onClick={() => handleAddSite()}>
                      <Plus size={15} /> Add Site(s)
                    </button>
                  </div>
                  {(siteInput.includes("\n") || siteInput.includes(",") || siteBatchLabel) && (
                    <input
                      className="input"
                      style={{ maxWidth: 340, padding: "7px 11px", fontSize: 12.5 }}
                      value={siteBatchLabel}
                      onChange={(e) => setSiteBatchLabel(e.target.value)}
                      placeholder="Batch name (optional, e.g. Social Media)"
                    />
                  )}
                </div>
                <div className="chips">
                  {QUICK_SITES.map((s) => (
                    <button key={s} className="chip" onClick={() => handleAddSite(s)}>
                      + {s}
                    </button>
                  ))}
                </div>
              </div>

              {siteBatches.length > 0 && (
                <div className="card" style={{ padding: "12px 16px" }}>
                  <div style={{ fontSize: 12, fontWeight: 600, color: "var(--text-dim)", marginBottom: 8 }}>
                    Bulk Import Batches
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {siteBatches.map((b) => (
                      <div
                        key={b.id}
                        style={{
                          display: "inline-flex",
                          alignItems: "center",
                          gap: 8,
                          padding: "5px 10px",
                          borderRadius: 9,
                          background: "var(--surface-2)",
                          border: "1px solid var(--border)",
                          fontSize: 12.5,
                        }}
                      >
                        <span>
                          <strong>{b.label}</strong> ({b.count})
                        </span>
                        <button
                          className="btn btn-danger"
                          style={{ padding: "3px 8px", fontSize: 11.5 }}
                          disabled={!canRelax}
                          title={canRelax ? "Delete entire batch" : "Unlock Type Toll first"}
                          onClick={() => handleRemoveSiteBatch(b)}
                        >
                          <Trash2 size={12} /> Delete Batch
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {snapshot.blockedSites.length === 0 ? (
                <div className="empty-state">
                  No blocked sites yet. Add a domain or path above to get started.
                </div>
              ) : (
                <div className="list">
                  {snapshot.blockedSites.map((site) => (
                    <div key={site.id} className="list-item">
                      <div>
                        <div className="item-title">{site.pattern}</div>
                        <div className="item-sub">
                          {describeRule(site.host, site.pathPrefix)}
                        </div>
                      </div>
                      <button
                        className="btn btn-ghost"
                        disabled={!canRelax}
                        title={
                          canRelax
                            ? "Remove site"
                            : "Unlock Type Toll first to remove blocked sites"
                        }
                        onClick={() => handleRemoveSite(site.id, site.pattern)}
                      >
                        <Trash2 size={15} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </section>
          )}

          {tab === "passages" && (
            <section>
              <div className="panel-header">
                <div>
                  <h1>Rotating Passages</h1>
                  <p>
                    Each unlock picks a random passage from this list. Up to 5% character error rate is allowed.
                  </p>
                </div>
                {snapshot.passages.length > 0 && (
                  <button
                    className="btn btn-danger"
                    disabled={!canRelax}
                    title={canRelax ? "Delete all passages" : "Unlock Type Toll first"}
                    onClick={handleRemoveAllPassages}
                  >
                    <Trash2 size={14} />
                    {confirmClear === "passages" ? "Confirm Delete All?" : "Delete All"}
                  </button>
                )}
              </div>

              <div className="card">
                {!editingPassage && (
                  <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                    <button
                      type="button"
                      className={`btn ${passageMode === "single" ? "btn-primary" : ""}`}
                      style={{ padding: "6px 12px", fontSize: 12.5 }}
                      onClick={() => setPassageMode("single")}
                    >
                      Single Passage
                    </button>
                    <button
                      type="button"
                      className={`btn ${passageMode === "bulk" ? "btn-primary" : ""}`}
                      style={{ padding: "6px 12px", fontSize: 12.5 }}
                      onClick={() => setPassageMode("bulk")}
                    >
                      Bulk Import (1 per line)
                    </button>
                  </div>
                )}

                {passageMode === "bulk" && !editingPassage ? (
                  (() => {
                    const nonEmptyLines = bulkPassagesText
                      .split(/\r?\n/)
                      .map((l) => l.trim())
                      .filter(Boolean);
                    const validCount = nonEmptyLines.filter((l) => l.length >= 20).length;
                    const shortCount = nonEmptyLines.length - validCount;
                    return (
                      <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                        <input
                          className="input"
                          value={passageBatchLabel}
                          onChange={(e) => setPassageBatchLabel(e.target.value)}
                          placeholder="Batch name (optional, e.g. Book Quotes) — lets you delete this import together later"
                        />
                        <textarea
                          className="textarea"
                          style={{ minHeight: 150 }}
                          value={bulkPassagesText}
                          onChange={(e) => setBulkPassagesText(e.target.value)}
                          placeholder="Paste your chunks here — each new line becomes a separate passage (minimum 20 characters per line)..."
                        />
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                          <span style={{ fontSize: 12.5, color: "var(--text-dim)" }}>
                            {validCount} chunk{validCount === 1 ? "" : "s"} ready
                            {shortCount > 0
                              ? ` • ${shortCount} short line${shortCount === 1 ? "" : "s"} (<20 chars) will be skipped`
                              : ""}
                          </span>
                          <button
                            className="btn btn-primary"
                            disabled={validCount === 0}
                            onClick={handleBulkImportPassages}
                          >
                            <Plus size={15} />
                            Import {validCount || ""} Passage{validCount === 1 ? "" : "s"}
                          </button>
                        </div>
                      </div>
                    );
                  })()
                ) : (
                  <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                    <input
                      className="input"
                      value={passageTitle}
                      onChange={(e) => setPassageTitle(e.target.value)}
                      placeholder="Passage title (optional)"
                    />
                    <textarea
                      className="textarea"
                      value={passageText}
                      onChange={(e) => setPassageText(e.target.value)}
                      placeholder="Write or paste a passage (minimum 20 characters)..."
                    />
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <span style={{ fontSize: 12.5, color: "var(--text-dim)" }}>
                        {passageText.trim().length} characters &middot; max{" "}
                        {Math.floor((passageText.trim().length * 5) / 100)} errors allowed
                      </span>
                      <div style={{ display: "flex", gap: 8 }}>
                        {editingPassage && (
                          <button
                            className="btn"
                            onClick={() => {
                              setEditingPassage(null);
                              setPassageTitle("");
                              setPassageText("");
                            }}
                          >
                            Cancel
                          </button>
                        )}
                        <button
                          className="btn btn-primary"
                          disabled={passageText.trim().length < 20}
                          onClick={handleSavePassage}
                        >
                          <Plus size={15} />
                          {editingPassage ? "Save Changes" : "Add Passage"}
                        </button>
                      </div>
                    </div>
                  </div>
                )}
              </div>

              {passageBatches.length > 0 && (
                <div className="card" style={{ padding: "12px 16px" }}>
                  <div style={{ fontSize: 12, fontWeight: 600, color: "var(--text-dim)", marginBottom: 8 }}>
                    Bulk Import Batches
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {passageBatches.map((b) => (
                      <div
                        key={b.id}
                        style={{
                          display: "inline-flex",
                          alignItems: "center",
                          gap: 8,
                          padding: "5px 10px",
                          borderRadius: 9,
                          background: "var(--surface-2)",
                          border: "1px solid var(--border)",
                          fontSize: 12.5,
                        }}
                      >
                        <span>
                          <strong>{b.label}</strong> ({b.count})
                        </span>
                        <button
                          className="btn btn-danger"
                          style={{ padding: "3px 8px", fontSize: 11.5 }}
                          disabled={!canRelax}
                          title={canRelax ? "Delete entire batch" : "Unlock Type Toll first"}
                          onClick={() => handleRemovePassageBatch(b)}
                        >
                          <Trash2 size={12} /> Delete Batch
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              <div className="list">
                {snapshot.passages.map((p) => {
                  const len = p.text.length;
                  const maxErr = Math.floor((len * 5) / 100);
                  return (
                    <div key={p.id} className="passage-card">
                      <div className="passage-top">
                        <div>
                          <div className="item-title">{p.title}</div>
                          <div className="item-sub">
                            {len} chars &middot; up to {maxErr} error{maxErr === 1 ? "" : "s"} allowed (5%)
                          </div>
                        </div>
                        <div style={{ display: "flex", gap: 4 }}>
                          <button
                            className="btn btn-ghost"
                            disabled={!canRelax}
                            title={
                              canRelax
                                ? "Edit passage"
                                : "Unlock Type Toll first to edit passages"
                            }
                            onClick={() => {
                              setPassageMode("single");
                              setEditingPassage(p);
                              setPassageTitle(p.title);
                              setPassageText(p.text);
                            }}
                          >
                            <Pencil size={15} />
                          </button>
                          <button
                            className="btn btn-ghost"
                            disabled={!canRelax}
                            title={
                              canRelax
                                ? "Delete passage"
                                : "Unlock Type Toll first to delete passages"
                            }
                            onClick={() => handleRemovePassage(p.id)}
                          >
                            <Trash2 size={15} />
                          </button>
                        </div>
                      </div>
                      <p className="passage-body">{p.text}</p>
                    </div>
                  );
                })}
              </div>
            </section>
          )}

          {tab === "mcq" && (
            <section>
              <div className="panel-header">
                <div>
                  <h1>Multiple Choice Questions</h1>
                  <p>
                    Answer correctly to earn +5 minutes immediately (choices are shuffled every time).
                    Miss the question and you type the explanation (&le; 5% errors) for +5 minutes instead.
                  </p>
                </div>
                {snapshot.mcqQuestions.length > 0 && (
                  <button
                    className="btn btn-danger"
                    disabled={!canRelax}
                    title={canRelax ? "Delete all MC questions" : "Unlock Type Toll first"}
                    onClick={handleRemoveAllMcqs}
                  >
                    <Trash2 size={14} />
                    {confirmClear === "mcq" ? "Confirm Delete All?" : "Delete All"}
                  </button>
                )}
              </div>

              <div className="card">
                <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                  <button
                    type="button"
                    className={`btn ${mcqMode === "bulk" ? "btn-primary" : ""}`}
                    style={{ padding: "6px 12px", fontSize: 12.5 }}
                    onClick={() => setMcqMode("bulk")}
                  >
                    Bulk Import (1 per line)
                  </button>
                  <button
                    type="button"
                    className={`btn ${mcqMode === "single" ? "btn-primary" : ""}`}
                    style={{ padding: "6px 12px", fontSize: 12.5 }}
                    onClick={() => setMcqMode("single")}
                  >
                    Single Question
                  </button>
                </div>

                {mcqMode === "bulk" ? (
                  (() => {
                    const lines = bulkMcqText
                      .split(/\r?\n/)
                      .map((l) => l.trim())
                      .filter(Boolean);
                    return (
                      <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                        <input
                          className="input"
                          value={mcqBatchLabel}
                          onChange={(e) => setMcqBatchLabel(e.target.value)}
                          placeholder="Group / batch name (optional, e.g. AWS SAA Deck) — tracks stats by group &amp; lets you delete together"
                        />
                        <div style={{ fontSize: 12, color: "var(--text-dim)", lineHeight: 1.5 }}>
                          Format (1 per line, 2+ choices, tag 1 or more with <code>correct=&quot;true&quot;</code>):{" "}
                          <code>
                            &lt;question&gt;...&lt;/question&gt;&lt;a&gt;...&lt;/a&gt;&lt;a
                            correct=&quot;true&quot;&gt;...&lt;/a&gt;&lt;explanation&gt;...&lt;/explanation&gt;
                          </code>
                        </div>
                        <textarea
                          className="textarea"
                          style={{ minHeight: 150, fontFamily: '"JetBrains Mono", Consolas, monospace', fontSize: 12.5 }}
                          value={bulkMcqText}
                          onChange={(e) => setBulkMcqText(e.target.value)}
                          placeholder='<question>Question text?</question><a>Wrong 1</a><a correct="true">Right answer</a><a>Wrong 2</a><explanation>Why the right answer is correct (min 20 chars)...</explanation>'
                        />
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                          <span style={{ fontSize: 12.5, color: "var(--text-dim)" }}>
                            {lines.length} line{lines.length === 1 ? "" : "s"} pasted
                          </span>
                          <button
                            className="btn btn-primary"
                            disabled={lines.length === 0}
                            onClick={handleBulkImportMcq}
                          >
                            <Plus size={15} /> Import {lines.length || ""} Question
                            {lines.length === 1 ? "" : "s"}
                          </button>
                        </div>
                      </div>
                    );
                  })()
                ) : (
                  <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                    <input
                      className="input"
                      list="mcq-existing-groups"
                      value={mcqSingleGroup}
                      onChange={(e) => setMcqSingleGroup(e.target.value)}
                      placeholder="Group name (optional, e.g. AWS SAA Deck — used for statistics)"
                    />
                    <datalist id="mcq-existing-groups">
                      {existingMcqGroups.map((g) => (
                        <option key={g} value={g} />
                      ))}
                    </datalist>
                    <input
                      className="input"
                      value={mcqQuestionInput}
                      onChange={(e) => setMcqQuestionInput(e.target.value)}
                      placeholder="Question prompt..."
                    />
                    <div style={{ display: "flex", flexDirection: "column", gap: 7 }}>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                        <span style={{ fontSize: 12, color: "var(--text-dim)" }}>
                          Answer choices (2+ required; check 1 or more correct):
                        </span>
                        <button
                          type="button"
                          className="btn"
                          style={{ padding: "4px 10px", fontSize: 12 }}
                          onClick={() =>
                            setMcqOptionsInput([...mcqOptionsInput, { text: "", correct: false }])
                          }
                        >
                          <Plus size={13} /> Add Choice
                        </button>
                      </div>
                      {mcqOptionsInput.map((opt, idx) => (
                        <div key={idx} style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <input
                            type="checkbox"
                            checked={opt.correct}
                            onChange={(e) => {
                              const next = [...mcqOptionsInput];
                              next[idx] = { ...next[idx], correct: e.target.checked };
                              setMcqOptionsInput(next);
                            }}
                            title="Mark as correct answer"
                          />
                          <input
                            className="input"
                            value={opt.text}
                            onChange={(e) => {
                              const next = [...mcqOptionsInput];
                              next[idx] = { ...next[idx], text: e.target.value };
                              setMcqOptionsInput(next);
                            }}
                            placeholder={`Choice ${idx + 1}`}
                          />
                          {mcqOptionsInput.length > 2 && (
                            <button
                              type="button"
                              className="btn btn-ghost"
                              title="Remove choice"
                              onClick={() =>
                                setMcqOptionsInput(mcqOptionsInput.filter((_, i) => i !== idx))
                              }
                            >
                              <Trash2 size={14} />
                            </button>
                          )}
                        </div>
                      ))}
                    </div>
                    <textarea
                      className="textarea"
                      value={mcqExplanationInput}
                      onChange={(e) => setMcqExplanationInput(e.target.value)}
                      placeholder="Explanation (minimum 20 characters — shown if correct, typed if wrong)..."
                    />
                    <div style={{ display: "flex", justifyContent: "flex-end" }}>
                      <button
                        className="btn btn-primary"
                        disabled={
                          !mcqQuestionInput.trim() ||
                          mcqExplanationInput.trim().length < 20 ||
                          mcqOptionsInput.filter((o) => o.text.trim().length > 0).length < 2 ||
                          !mcqOptionsInput.some((o) => o.correct && o.text.trim().length > 0)
                        }
                        onClick={handleAddSingleMcq}
                      >
                        <Plus size={15} /> Add Question
                      </button>
                    </div>
                  </div>
                )}
              </div>

              {mcqBatches.length > 0 && (
                <div className="card" style={{ padding: "12px 16px" }}>
                  <div style={{ fontSize: 12, fontWeight: 600, color: "var(--text-dim)", marginBottom: 8 }}>
                    Bulk Import Batches
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {mcqBatches.map((b) => (
                      <div
                        key={b.id}
                        style={{
                          display: "inline-flex",
                          alignItems: "center",
                          gap: 8,
                          padding: "5px 10px",
                          borderRadius: 9,
                          background: "var(--surface-2)",
                          border: "1px solid var(--border)",
                          fontSize: 12.5,
                        }}
                      >
                        <span>
                          <strong>{b.label}</strong> ({b.count})
                        </span>
                        <button
                          className="btn btn-danger"
                          style={{ padding: "3px 8px", fontSize: 11.5 }}
                          disabled={!canRelax}
                          title={canRelax ? "Delete entire batch" : "Unlock Type Toll first"}
                          onClick={() => handleRemoveMcqBatch(b)}
                        >
                          <Trash2 size={12} /> Delete Batch
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {snapshot.mcqQuestions.length === 0 ? (
                <div className="empty-state">
                  No MC questions yet. Paste one or more tagged lines above to add them to your unlock rotation.
                </div>
              ) : (
                <div className="list">
                  {snapshot.mcqQuestions.map((q) => {
                    const expLen = q.explanation.length;
                    const maxErr = Math.floor((expLen * 5) / 100);
                    return (
                      <div key={q.id} className="passage-card">
                        <div className="passage-top">
                          <div style={{ display: "flex", flexDirection: "column", gap: 5 }}>
                            {q.batchLabel && (
                              <span className="group-pill" style={{ width: "fit-content" }}>
                                {q.batchLabel}
                              </span>
                            )}
                            <div className="item-title" style={{ lineHeight: 1.45 }}>
                              {q.question}
                            </div>
                          </div>
                          <button
                            className="btn btn-ghost"
                            disabled={!canRelax}
                            title={
                              canRelax
                                ? "Delete MC question"
                                : "Unlock Type Toll first to delete MC questions"
                            }
                            onClick={() => handleRemoveMcq(q.id)}
                          >
                            <Trash2 size={15} />
                          </button>
                        </div>
                        <div style={{ display: "flex", flexDirection: "column", gap: 4, marginBottom: 10 }}>
                          {q.options.map((opt, idx) => (
                            <div
                              key={idx}
                              style={{
                                fontSize: 12.5,
                                color: opt.correct ? "var(--ok)" : "var(--text-dim)",
                                fontWeight: opt.correct ? 600 : 400,
                              }}
                            >
                              {opt.correct ? "✓ " : "• "}
                              {opt.text}
                            </div>
                          ))}
                        </div>
                        <div className="item-sub" style={{ marginBottom: 4 }}>
                          Explanation ({expLen} chars &middot; max {maxErr} errors if typed):
                        </div>
                        <p className="passage-body">{q.explanation}</p>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          )}

          {tab === "stats" && (
            <StatsDashboard
              totalAttemptsHint={snapshot.mcqStatsSummary.totalAttempts}
              questionCount={snapshot.mcqQuestions.length}
              onNotify={notify}
              onStatsReset={refresh}
            />
          )}

          {tab === "browsers" && (
            <section>
              <div className="panel-header">
                <div>
                  <h1>Browsers &amp; Watchdog</h1>
                  <p>
                    While locked, any watched browser with a visible window and no active extension
                    heartbeat is terminated after a 7-second startup grace period.
                  </p>
                </div>
              </div>

              <div className="card">
                <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
                  <AlertTriangle size={18} color="#fbbf24" style={{ flexShrink: 0, marginTop: 2 }} />
                  <div style={{ fontSize: 13, color: "#cbd5e1", lineHeight: 1.55 }}>
                    <strong>Install the Type Toll extension in every browser you use:</strong>
                    <br />
                    &bull; <strong>Chrome / Edge / Brave / Opera / Vivaldi / Arc:</strong> Open{" "}
                    <code>chrome://extensions</code> (or <code>edge://extensions</code>), enable Developer
                    Mode, and load the packaged <code>chromium</code> extension (and allow in Incognito).
                    <br />
                    &bull; <strong>Firefox / LibreWolf / Waterfox / Zen:</strong> Install the{" "}
                    <code>firefox</code> extension (or load temporarily via <code>about:debugging</code> in dev).
                  </div>
                </div>
              </div>

              <div className="list">
                {snapshot.watchedBrowsers.map((wb) => {
                  const status = snapshot.connectedBrowsers.find(
                    (c) => c.browserId === wb.id
                  );
                  const connected = Boolean(status?.connected);
                  return (
                    <div key={wb.id} className="list-item">
                      <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                        <span className={`dot ${connected ? "ok" : "off"}`} />
                        <div>
                          <div className="item-title">{wb.name}</div>
                          <div className="item-sub">
                            {connected
                              ? `Extension connected (v${status?.extensionVersion || "0.1.0"})`
                              : "No active extension heartbeat"}
                          </div>
                        </div>
                      </div>

                      <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                        <span style={{ fontSize: 12, color: "var(--text-dim)" }}>
                          {wb.enabled ? "Watched" : "Ignored"}
                        </span>
                        <button
                          className={`toggle ${wb.enabled ? "on" : ""}`}
                          disabled={wb.enabled && !canRelax}
                          title={
                            wb.enabled && !canRelax
                              ? "Unlock Type Toll first to stop watching a browser"
                              : "Toggle watchdog enforcement"
                          }
                          onClick={() => handleToggleBrowser(wb.id, !wb.enabled)}
                        >
                          <span className="toggle-knob" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </section>
          )}

          {tab === "settings" && (
            <section>
              <div className="panel-header">
                <div>
                  <h1>Settings &amp; Lock Triggers</h1>
                  <p>
                    All app data is managed automatically by Type Toll—no manual folders or config files required.
                  </p>
                </div>
              </div>

              <div className="list" style={{ marginBottom: 18 }}>
                <div className="list-item">
                  <div>
                    <div className="item-title">Launch Type Toll on Windows login</div>
                    <div className="item-sub">
                      Starts silently in the system tray and always boots in the Locked state.
                    </div>
                  </div>
                  <button
                    className={`toggle ${snapshot.autostart ? "on" : ""}`}
                    disabled={snapshot.autostart && !canRelax}
                    title={
                      snapshot.autostart && !canRelax
                        ? "Unlock Type Toll first to disable launch on login"
                        : "Toggle launch on login"
                    }
                    onClick={() => handleToggleAutostart(!snapshot.autostart)}
                  >
                    <span className="toggle-knob" />
                  </button>
                </div>
              </div>

              <div className="card" style={{ marginBottom: 18 }}>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 12,
                    marginBottom: 14,
                    flexWrap: "wrap",
                  }}
                >
                  <div>
                    <div className="item-title" style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <Mic size={16} color="#818cf8" /> Read-Aloud (Local Offline English Voice)
                    </div>
                    <div className="item-sub">
                      Read passages aloud instead of typing using your microphone or communications headset.
                      All speech recognition and phonetic homophone matching runs 100% locally.
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn"
                    style={{ padding: "6px 10px", fontSize: 12 }}
                    onClick={refreshVoiceStatus}
                  >
                    <RefreshCw size={13} /> Refresh Mics
                  </button>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
                  <div className="list-item" style={{ background: "var(--surface-2)" }}>
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="item-title">Core Voice Bundle (~63 MB: Streaming ASR + Neural G2P)</div>
                      <div className="item-sub">
                        {voiceStatus?.model.ready
                          ? "Downloaded and ready. Uses dynamic OpenPhonemizer neural IPA + boundary-free PanPhon articulatory matching."
                          : voiceStatus?.model.downloading
                            ? voiceStatus.model.phase === "extracting"
                              ? "Extracting streaming ASR files..."
                              : `Downloading voice bundle... ${Math.round(voiceStatus.model.percent)}%`
                            : voiceStatus?.model.error
                              ? `Download error: ${voiceStatus.model.error}`
                              : "Required for Read-Aloud mode. Loaded lazily only while reading so idle RAM stays ~25 MB."}
                      </div>
                      {voiceStatus?.model.downloading && (
                        <div className="vu-track" style={{ marginTop: 8 }}>
                          <div
                            className="vu-fill"
                            style={{ width: `${Math.round(voiceStatus.model.percent)}%` }}
                          />
                        </div>
                      )}
                    </div>
                    {voiceStatus?.model.ready ? (
                      <span
                        style={{
                          fontSize: 12,
                          fontWeight: 700,
                          color: "var(--ok)",
                          background: "var(--ok-bg)",
                          border: "1px solid rgba(52, 211, 153, 0.35)",
                          borderRadius: 999,
                          padding: "4px 10px",
                        }}
                      >
                        Ready
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={Boolean(voiceStatus?.model.downloading)}
                        onClick={async () => {
                          try {
                            const model = await api.downloadVoiceModel();
                            setVoiceStatus((prev) =>
                              prev
                                ? { ...prev, model }
                                : {
                                    model,
                                    devices: [],
                                    activeChallengeId: null,
                                    activeDeviceName: null,
                                    micTestActive: false,
                                  }
                            );
                          } catch (err) {
                            notify("error", String(err));
                          }
                        }}
                      >
                        <Download size={14} />
                        {voiceStatus?.model.downloading ? "Downloading..." : "Download Bundle"}
                      </button>
                    )}
                  </div>

                  <div className="list-item" style={{ background: "var(--surface-2)" }}>
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="item-title">Direct Acoustic Verifier (~339 MB: Wav2Vec2 CTC GOP)</div>
                      <div className="item-sub">
                        {voiceStatus?.model.gopReady
                          ? "Active. Directly verifies your raw voice waveform against expected IPA phonemes to rescue ASR mishearings."
                          : voiceStatus?.model.gopDownloading
                            ? `Downloading acoustic verifier... ${Math.round(voiceStatus.model.gopPercent)}%`
                            : voiceStatus?.model.gopError
                              ? `Download error: ${voiceStatus.model.gopError}`
                              : "Recommended. Directly checks raw voice audio via CTC Goodness-of-Pronunciation when a word is missed."}
                      </div>
                      {voiceStatus?.model.gopDownloading && (
                        <div className="vu-track" style={{ marginTop: 8 }}>
                          <div
                            className="vu-fill"
                            style={{ width: `${Math.round(voiceStatus.model.gopPercent)}%` }}
                          />
                        </div>
                      )}
                    </div>
                    {voiceStatus?.model.gopReady ? (
                      <span
                        style={{
                          fontSize: 12,
                          fontWeight: 700,
                          color: "var(--ok)",
                          background: "var(--ok-bg)",
                          border: "1px solid rgba(52, 211, 153, 0.35)",
                          borderRadius: 999,
                          padding: "4px 10px",
                        }}
                      >
                        Active
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="btn"
                        disabled={Boolean(voiceStatus?.model.gopDownloading)}
                        onClick={async () => {
                          try {
                            const model = await api.downloadGopModel();
                            setVoiceStatus((prev) =>
                              prev
                                ? { ...prev, model }
                                : {
                                    model,
                                    devices: [],
                                    activeChallengeId: null,
                                    activeDeviceName: null,
                                    micTestActive: false,
                                  }
                            );
                          } catch (err) {
                            notify("error", String(err));
                          }
                        }}
                      >
                        <Download size={14} />
                        {voiceStatus?.model.gopDownloading ? "Downloading..." : "Download Verifier"}
                      </button>
                    )}
                  </div>

                  <div className="list-item" style={{ background: "var(--surface-2)", flexWrap: "wrap", gap: 12 }}>
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="item-title">Microphone / Communications Device</div>
                      <div className="item-sub">
                        Auto mode prefers your Windows Default Communications headset first, then falls back to System Default.
                      </div>
                    </div>
                    <select
                      className="select-input"
                      style={{ maxWidth: 320 }}
                      value={snapshot.voiceConfig.deviceId || "auto"}
                      onChange={async (e) => {
                        try {
                          await api.setVoiceConfig({ deviceId: e.target.value });
                          if (micTesting) {
                            await api.stopMicTest();
                            const devName = await api.startMicTest();
                            setMicTestDevice(devName);
                          }
                          notify("ok", "Updated microphone preference");
                          refresh();
                        } catch (err) {
                          notify("error", String(err));
                        }
                      }}
                    >
                      <option value="auto">Auto (Communications device first)</option>
                      <option value="default">System Default Microphone</option>
                      {(voiceStatus?.devices ?? []).map((d) => {
                        const tags: string[] = [];
                        if (d.isDefaultCommunications) tags.push("Communications");
                        if (d.isDefaultConsole) tags.push("Default");
                        return (
                          <option key={d.id} value={d.id}>
                            {tags.length ? `${d.name} [${tags.join(", ")}]` : d.name}
                          </option>
                        );
                      })}
                    </select>
                  </div>

                  <div className="list-item" style={{ background: "var(--surface-2)", flexWrap: "wrap", gap: 12 }}>
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="item-title">Test Microphone Input</div>
                      <div className="item-sub">
                        {micTesting
                          ? `Capturing: ${micTestDevice || "Active mic"} — speak to check audio level`
                          : "Verify your headset or microphone picks up speech cleanly."}
                      </div>
                      {micTesting && (
                        <div className="vu-track" style={{ marginTop: 8 }}>
                          <div
                            className="vu-fill"
                            style={{ width: `${Math.min(100, Math.round(micTestLevel * 100))}%` }}
                          />
                        </div>
                      )}
                    </div>
                    <button
                      type="button"
                      className={`btn ${micTesting ? "btn-danger" : ""}`}
                      onClick={async () => {
                        if (micTesting) {
                          await api.stopMicTest().catch(() => {});
                          setMicTesting(false);
                          setMicTestLevel(0);
                        } else {
                          try {
                            const devName = await api.startMicTest();
                            setMicTestDevice(devName);
                            setMicTesting(true);
                          } catch (err) {
                            notify("error", String(err));
                          }
                        }
                      }}
                    >
                      {micTesting ? (
                        <>
                          <MicOff size={14} /> Stop Test
                        </>
                      ) : (
                        <>
                          <Mic size={14} /> Test Mic
                        </>
                      )}
                    </button>
                  </div>

                  <div className="list-item" style={{ background: "var(--surface-2)", flexWrap: "wrap", gap: 12 }}>
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="item-title">Read-Aloud Accuracy Threshold</div>
                      <div className="item-sub">
                        Minimum percentage of passage words matched phonetically before auto-unlocking.
                      </div>
                    </div>
                    <select
                      className="select-input"
                      value={String(snapshot.voiceConfig.accuracyPercent || 85)}
                      onChange={async (e) => {
                        try {
                          await api.setVoiceConfig({ accuracyPercent: parseInt(e.target.value, 10) });
                          notify("ok", `Read-Aloud accuracy threshold set to ${e.target.value}%`);
                          refresh();
                        } catch (err) {
                          notify("error", String(err));
                        }
                      }}
                    >
                      <option value="75">75% — Very Forgiving</option>
                      <option value="80">80% — Forgiving</option>
                      <option value="85">85% — Balanced Forgiving (Default)</option>
                      <option value="90">90% — Strict</option>
                      <option value="95">95% — Very Strict</option>
                    </select>
                  </div>
                </div>
              </div>

              <div className="info-grid">
                <div className="info-box">
                  <strong>Automatic Re-Lock Triggers</strong>
                  <span>
                    Re-locks automatically on boot, unlock timer expiry, Windows screen lock
                    (Win+L), sleep / Modern Standby, logout, shutdown, or manual Lock Now.
                  </span>
                </div>
                <div className="info-box">
                  <strong>Fail-Closed Extension Cache</strong>
                  <span>
                    If Type Toll crashes or stops running, installed extensions keep blocking your
                    cached blocklist until the app reconnects.
                  </span>
                </div>
                <div className="info-box">
                  <strong>Zero Network Interference</strong>
                  <span>
                    No hosts file edits and no OS proxies—NordVPN, DNS-over-HTTPS, and game
                    launchers stay completely untouched.
                  </span>
                </div>
              </div>
            </section>
          )}
        </main>
      </div>

      {showUnlockModal && (
        <UnlockModal
          remainingSeconds={snapshot.locked ? null : liveRemainingSeconds}
          voiceConfig={snapshot.voiceConfig}
          onClose={() => setShowUnlockModal(false)}
          onTimeAdded={(mins) => {
            notify("ok", `Added +${mins} min to your unlock timer`);
            refresh();
          }}
        />
      )}

      {toast && <div className={`toast ${toast.kind}`}>{toast.text}</div>}
    </div>
  );
}
