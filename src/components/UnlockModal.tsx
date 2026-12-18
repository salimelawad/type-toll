import { useCallback, useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { X, Plus, CheckCircle2, Mic, MicOff, Keyboard, Download, RotateCcw } from "lucide-react";
import { api } from "../api";
import type {
  AlignmentProgress,
  IssuedChallenge,
  McqAnswerResult,
  VoiceConfig,
  VoiceStatusSnapshot,
} from "../types";

interface Props {
  remainingSeconds: number | null;
  voiceConfig: VoiceConfig;
  onClose: () => void;
  onTimeAdded: (addedMinutes: number) => void;
}

function normalize(str: string): string {
  return str
    .trim()
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .replace(/[\u2018\u2019\u2032]/g, "'")
    .replace(/[\u201C\u201D\u2033]/g, '"')
    .replace(/[\u2013\u2014]/g, "-")
    .replace(/\u00A0/g, " ");
}

function levenshtein(a: string, b: string): number {
  const m = a.length;
  const n = b.length;
  if (m === 0) return n;
  if (n === 0) return m;
  let prev = new Array<number>(n + 1);
  let curr = new Array<number>(n + 1);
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

function formatSecs(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${m}m ${r}s`;
  if (m > 0) return `${m}m ${r}s`;
  return `${r}s`;
}

const INCREMENTS = [1, 2, 3, 5];
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

export function UnlockModal({ remainingSeconds, voiceConfig, onClose, onTimeAdded }: Props) {
  const [challenge, setChallenge] = useState<IssuedChallenge | null>(null);
  const [typed, setTyped] = useState("");
  const [inputMode, setInputMode] = useState<"type" | "read">(
    voiceConfig.preferredMode === "read" ? "read" : "type"
  );
  const [selectedOptions, setSelectedOptions] = useState<number[]>([]);
  const [mcqResult, setMcqResult] = useState<McqAnswerResult | null>(null);
  const [minutes, setMinutes] = useState(5);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Voice Read-Aloud state
  const [voiceStatus, setVoiceStatus] = useState<VoiceStatusSnapshot | null>(null);
  const [selectedDeviceId, setSelectedDeviceId] = useState(voiceConfig.deviceId || "auto");
  const [voiceListening, setVoiceListening] = useState(false);
  const [voiceStartedForChallenge, setVoiceStartedForChallenge] = useState(false);
  const [voiceDeviceLabel, setVoiceDeviceLabel] = useState("");
  const [voiceLevel, setVoiceLevel] = useState(0);
  const [voiceProgress, setVoiceProgress] = useState<AlignmentProgress | null>(null);

  const challengeIdRef = useRef<string | null>(null);
  const autoSubmittedChallengeRef = useRef<string | null>(null);
  challengeIdRef.current = challenge?.challengeId ?? null;

  const refreshVoiceStatus = useCallback(() => {
    api
      .getVoiceStatus()
      .then(setVoiceStatus)
      .catch(() => {});
  }, []);

  const loadFresh = useCallback((clearBanner = true, keepError = false) => {
    api.stopVoiceReading(challengeIdRef.current).catch(() => {});
    if (!keepError) setErrorMsg(null);
    if (clearBanner) setSuccessMsg(null);
    setTyped("");
    setSelectedOptions([]);
    setMcqResult(null);
    setVoiceListening(false);
    setVoiceStartedForChallenge(false);
    setVoiceProgress(null);
    setVoiceLevel(0);
    autoSubmittedChallengeRef.current = null;
    api
      .issueChallenge()
      .then((ch) => {
        setChallenge(ch);
        if (ch.kind === "mcq" && ch.answeredWrong && ch.explanation) {
          setSelectedOptions(ch.selectedIndices ?? []);
          setMcqResult({
            correct: false,
            unlocked: false,
            addedMinutes: 0,
            remainingSeconds: null,
            correctIndices: ch.correctIndices ?? [],
            explanation: ch.explanation,
            targetLen: ch.targetLen ?? ch.explanation.length,
            maxAllowedErrors:
              ch.maxAllowedErrors ?? Math.floor((ch.explanation.length * 5) / 100),
          });
        }
      })
      .catch((err) => setErrorMsg(String(err)));
  }, []);

  useEffect(() => {
    loadFresh(true);
    refreshVoiceStatus();
    return () => {
      api.stopVoiceReading(challengeIdRef.current).catch(() => {});
    };
  }, [loadFresh, refreshVoiceStatus]);

  useEffect(() => {
    const unlistenPromise = api.onVoiceEvent((ev) => {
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
        return;
      }

      const activeId = challengeIdRef.current;
      if ("challengeId" in ev && ev.challengeId && ev.challengeId !== activeId) {
        return;
      }

      if (ev.type === "sessionStarted") {
        setVoiceListening(true);
        setVoiceStartedForChallenge(true);
        setVoiceDeviceLabel(ev.deviceName);
        setVoiceProgress(ev.progress);
      } else if (ev.type === "progress") {
        setVoiceProgress(ev.progress);
        setVoiceLevel(ev.level);
      } else if (ev.type === "autoUnlocked") {
        setVoiceListening(false);
        setVoiceStartedForChallenge(false);
        setVoiceLevel(0);
        setVoiceProgress(ev.progress);
        setSuccessMsg(
          `Read-Aloud passed! Auto-unlocked +${ev.addedMinutes} min. Complete the next challenge below to stack more, or close when done.`
        );
        onTimeAdded(ev.addedMinutes);
        loadFresh(false);
      } else if (ev.type === "sessionStopped") {
        setVoiceListening(false);
        setVoiceLevel(0);
      } else if (ev.type === "error") {
        setVoiceListening(false);
        setVoiceLevel(0);
        setErrorMsg(ev.message);
      }
    });

    return () => {
      unlistenPromise.then((fn) => fn());
    };
  }, [loadFresh, onTimeAdded]);

  const activeTypingTarget = useMemo(() => {
    if (!challenge) return null;
    if (challenge.kind === "passage") {
      return {
        title: challenge.passageTitle,
        text: challenge.passageText,
        targetLen: challenge.targetLen,
        maxAllowedErrors: challenge.maxAllowedErrors,
      };
    }
    if (mcqResult && !mcqResult.correct) {
      return {
        title: "Incorrect — Type or read the explanation aloud to earn your time",
        text: mcqResult.explanation,
        targetLen: mcqResult.targetLen,
        maxAllowedErrors: mcqResult.maxAllowedErrors,
      };
    }
    return null;
  }, [challenge, mcqResult]);

  const stats = useMemo(() => {
    if (!activeTypingTarget) return null;
    const normTarget = normalize(activeTypingTarget.text);
    const normTyped = normalize(typed);
    const dist = levenshtein(normTyped, normTarget);
    const errRate = (dist / Math.max(1, normTarget.length)) * 100;
    const acc = Math.max(0, 100 - errRate);
    const passes = dist * 100 <= normTarget.length * 5;
    const typedFullLength = normTyped.length >= normTarget.length;
    return { dist, acc, passes, typedFullLength };
  }, [activeTypingTarget, typed]);

  const modeLocked =
    inputMode === "type" ? typed.length > 0 : voiceListening || voiceStartedForChallenge;

  const handleSwitchInputMode = async (next: "type" | "read") => {
    if (next === inputMode || modeLocked) return;
    setInputMode(next);
    setErrorMsg(null);
    try {
      await api.setVoiceConfig({ preferredMode: next });
    } catch {}
  };

  const handleResetMode = async () => {
    await api.stopVoiceReading(challengeIdRef.current).catch(() => {});
    setTyped("");
    setVoiceListening(false);
    setVoiceStartedForChallenge(false);
    setVoiceProgress(null);
    setVoiceLevel(0);
    setErrorMsg(null);
    autoSubmittedChallengeRef.current = null;
  };

  const handleStartVoice = async () => {
    if (!challenge) return;
    setErrorMsg(null);
    try {
      const res = await api.startVoiceReading(challenge.challengeId, minutes);
      setVoiceListening(true);
      setVoiceStartedForChallenge(true);
      setVoiceDeviceLabel(res.deviceName);
      setVoiceProgress(res.progress);
    } catch (err) {
      setErrorMsg(String(err));
      setVoiceListening(false);
    }
  };

  const handleStopVoice = async () => {
    setVoiceListening(false);
    setVoiceLevel(0);
    await api.stopVoiceReading(challenge?.challengeId ?? null).catch(() => {});
  };

  const handleDownloadModel = async () => {
    setErrorMsg(null);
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
      setErrorMsg(String(err));
    }
  };

  const handleDeviceChange = async (deviceId: string) => {
    setSelectedDeviceId(deviceId);
    try {
      await api.setVoiceConfig({ deviceId });
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleToggleOption = (idx: number) => {
    if (!challenge || challenge.kind !== "mcq" || mcqResult) return;
    const req = Math.max(1, challenge.correctCount || 1);
    if (req === 1) {
      setSelectedOptions([idx]);
      return;
    }
    setSelectedOptions((prev) => {
      if (prev.includes(idx)) return prev.filter((x) => x !== idx);
      if (prev.length >= req) return prev;
      return [...prev, idx];
    });
  };

  const handleSubmitMcq = async () => {
    if (!challenge || challenge.kind !== "mcq" || selectedOptions.length === 0 || submitting) return;
    setSubmitting(true);
    setErrorMsg(null);
    try {
      const res = await api.submitMcqAnswer(challenge.challengeId, selectedOptions, minutes);
      setMcqResult(res);
      if (res.correct) {
        setSuccessMsg(`Correct! Added +${res.addedMinutes} min to your timer.`);
        onTimeAdded(res.addedMinutes);
      }
    } catch (err) {
      const msg = String(err);
      setErrorMsg(msg);
      if (/already answered incorrectly|already completed/i.test(msg)) {
        loadFresh(false, true);
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleSubmitTyping = useCallback(async () => {
    if (!challenge || !activeTypingTarget || submitting) return;
    setSubmitting(true);
    setErrorMsg(null);
    try {
      const result = await api.submitChallenge(challenge.challengeId, typed, minutes);
      if (result.passed) {
        setSuccessMsg(
          `Auto-unlocked +${minutes} min! Complete the next challenge below to stack more, or close when done.`
        );
        onTimeAdded(minutes);
        loadFresh(false);
      } else {
        autoSubmittedChallengeRef.current = null;
        setErrorMsg(
          `Too many errors (${result.distance} errors, ${result.errorRatePercent.toFixed(1)}% error rate). Max allowed is ${result.maxAllowedErrors} (5%).`
        );
      }
    } catch (err) {
      autoSubmittedChallengeRef.current = null;
      const msg = String(err);
      setErrorMsg(msg);
      if (/already completed|no longer active/i.test(msg)) {
        loadFresh(false, true);
      }
    } finally {
      setSubmitting(false);
    }
  }, [challenge, activeTypingTarget, submitting, typed, minutes, onTimeAdded, loadFresh]);

  // Auto-unlock for Typing once passing (<= 5% errors) AND user has typed at least full passage length
  useEffect(() => {
    if (
      inputMode === "type" &&
      challenge &&
      activeTypingTarget &&
      stats &&
      stats.passes &&
      stats.typedFullLength &&
      !submitting &&
      autoSubmittedChallengeRef.current !== challenge.challengeId
    ) {
      autoSubmittedChallengeRef.current = challenge.challengeId;
      handleSubmitTyping();
    }
  }, [inputMode, challenge, activeTypingTarget, stats, submitting, handleSubmitTyping]);

  const mcqWon = Boolean(mcqResult?.correct);
  const modelReady = Boolean(voiceStatus?.model.ready);
  const modelDownloading = Boolean(voiceStatus?.model.downloading);

  const renderVoicePassage = () => {
    if (!activeTypingTarget) return null;
    const chars = Array.from(activeTypingTarget.text);
    const spans = voiceProgress?.wordSpans;
    if (!spans || spans.length === 0) {
      return <span className="ch-rem">{activeTypingTarget.text}</span>;
    }

    const nodes: ReactElement[] = [];
    let cursor = 0;
    spans.forEach((sp, i) => {
      if (sp.startChar > cursor) {
        const gap = chars.slice(cursor, sp.startChar).join("");
        const prevMatched = i > 0 && spans[i - 1].status === "matched";
        nodes.push(
          <span key={`g-${i}`} className={prevMatched ? "ch-ok" : "ch-rem"}>
            {gap}
          </span>
        );
      }
      const wordStr = chars.slice(sp.startChar, sp.endChar).join("");
      let cls = "ch-rem";
      if (sp.status === "matched") cls = "ch-ok";
      else if (sp.status === "active") cls = "w-active";
      else if (sp.status === "missed") cls = "w-missed";
      nodes.push(
        <span key={`w-${i}`} className={cls}>
          {wordStr}
        </span>
      );
      cursor = sp.endChar;
    });
    if (cursor < chars.length) {
      const tail = chars.slice(cursor).join("");
      const lastMatched = spans.length > 0 && spans[spans.length - 1].status === "matched";
      nodes.push(
        <span key="tail" className={lastMatched ? "ch-ok" : "ch-rem"}>
          {tail}
        </span>
      );
    }
    return nodes;
  };

  return (
    <div
      className="modal-backdrop"
      onClick={() => {
        api.stopVoiceReading(challengeIdRef.current).catch(() => {});
        onClose();
      }}
    >
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginBottom: 8,
          }}
        >
          <div>
            <h2 style={{ margin: 0, fontSize: 18 }}>
              {remainingSeconds && remainingSeconds > 0
                ? "Add More Unlock Time (+5 min max)"
                : "Complete Challenge to Unlock (+5 min max)"}
            </h2>
            <p style={{ margin: "3px 0 0 0", fontSize: 12.5, color: "var(--text-dim)" }}>
              {remainingSeconds && remainingSeconds > 0
                ? `Currently banked: ${formatSecs(remainingSeconds)} \u00B7 Auto-unlocks on completion`
                : "Answer MC questions, type the passage, or read aloud to auto-unlock +5 min"}
            </p>
          </div>
          <button
            className="btn btn-ghost"
            onClick={() => {
              api.stopVoiceReading(challengeIdRef.current).catch(() => {});
              onClose();
            }}
            aria-label="Close"
          >
            <X size={18} />
          </button>
        </div>

        {successMsg && (
          <div
            style={{
              marginTop: 10,
              padding: "10px 13px",
              borderRadius: 10,
              background: "var(--ok-bg)",
              border: "1px solid rgba(52, 211, 153, 0.35)",
              color: "#a7f3d0",
              fontSize: 12.5,
            }}
          >
            {successMsg}
          </div>
        )}

        {challenge ? (
          <>
            {challenge.kind === "mcq" && (
              <div style={{ marginTop: 14 }}>
                {challenge.groupLabel && (
                  <div
                    style={{
                      display: "inline-flex",
                      alignItems: "center",
                      fontSize: 11.5,
                      fontWeight: 600,
                      color: "#c7d2fe",
                      background: "rgba(99, 102, 241, 0.14)",
                      border: "1px solid rgba(99, 102, 241, 0.3)",
                      borderRadius: 999,
                      padding: "3px 10px",
                      marginBottom: 8,
                    }}
                  >
                    {challenge.groupLabel}
                  </div>
                )}
                <p style={{ margin: "0 0 10px 0", fontSize: 15, fontWeight: 600, lineHeight: 1.55 }}>
                  {challenge.question}
                </p>
                {challenge.correctCount > 1 && (
                  <div
                    style={{
                      fontSize: 12.5,
                      fontWeight: 600,
                      color: "#a5b4fc",
                      marginBottom: 10,
                    }}
                  >
                    Select {challenge.correctCount} answers ({selectedOptions.length} /{" "}
                    {challenge.correctCount} selected)
                  </div>
                )}
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  {challenge.options.map((opt, idx) => {
                    const isSelected = selectedOptions.includes(idx);
                    const isCorrectOpt = mcqResult && mcqResult.correctIndices.includes(idx);
                    const isWrongPick =
                      mcqResult && !mcqResult.correct && isSelected && !isCorrectOpt;
                    let border = "var(--border)";
                    let bg = "var(--surface-2)";
                    if (isCorrectOpt) {
                      border = "rgba(52, 211, 153, 0.65)";
                      bg = "rgba(52, 211, 153, 0.16)";
                    } else if (isWrongPick) {
                      border = "rgba(251, 113, 133, 0.65)";
                      bg = "rgba(251, 113, 133, 0.16)";
                    } else if (isSelected) {
                      border = "var(--accent-hover)";
                      bg = "rgba(99, 102, 241, 0.22)";
                    }
                    return (
                      <button
                        key={idx}
                        type="button"
                        disabled={Boolean(mcqResult)}
                        onClick={() => handleToggleOption(idx)}
                        style={{
                          display: "flex",
                          alignItems: "flex-start",
                          gap: 10,
                          width: "100%",
                          textAlign: "left",
                          padding: "10px 13px",
                          borderRadius: 10,
                          border: `1px solid ${border}`,
                          background: bg,
                          color: "var(--text)",
                          fontSize: 13.5,
                          lineHeight: 1.45,
                          cursor: mcqResult ? "default" : "pointer",
                        }}
                      >
                        <span
                          style={{
                            flexShrink: 0,
                            width: 22,
                            height: 22,
                            borderRadius: 6,
                            background: "rgba(255,255,255,0.08)",
                            display: "grid",
                            placeItems: "center",
                            fontSize: 11.5,
                            fontWeight: 700,
                          }}
                        >
                          {LETTERS[idx] || idx + 1}
                        </span>
                        <span>{opt}</span>
                      </button>
                    );
                  })}
                </div>

                {mcqWon && mcqResult && (
                  <div
                    style={{
                      marginTop: 14,
                      padding: "12px 14px",
                      borderRadius: 10,
                      background: "rgba(52, 211, 153, 0.12)",
                      border: "1px solid rgba(52, 211, 153, 0.35)",
                      color: "#d1fae5",
                      fontSize: 13,
                      lineHeight: 1.55,
                    }}
                  >
                    <strong style={{ display: "block", marginBottom: 4, color: "var(--ok)" }}>
                      Explanation
                    </strong>
                    {mcqResult.explanation}
                  </div>
                )}
              </div>
            )}

            {activeTypingTarget && (
              <>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 10,
                    marginTop: 14,
                    flexWrap: "wrap",
                  }}
                >
                  <div className="segmented" role="tablist" aria-label="Completion mode">
                    <button
                      type="button"
                      className={`seg-btn ${inputMode === "type" ? "active" : ""}`}
                      disabled={modeLocked && inputMode !== "type"}
                      title={
                        modeLocked && inputMode !== "type"
                          ? "Finish or reset this passage to switch modes"
                          : ""
                      }
                      onClick={() => handleSwitchInputMode("type")}
                    >
                      <span style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
                        <Keyboard size={13} /> Type Passage
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`seg-btn ${inputMode === "read" ? "active" : ""}`}
                      disabled={modeLocked && inputMode !== "read"}
                      title={
                        modeLocked && inputMode !== "read"
                          ? "Finish or reset this passage to switch modes"
                          : ""
                      }
                      onClick={() => handleSwitchInputMode("read")}
                    >
                      <span style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
                        <Mic size={13} /> Read Aloud (Local)
                      </span>
                    </button>
                  </div>

                  {modeLocked && (
                    <button
                      type="button"
                      className="btn"
                      style={{ padding: "5px 10px", fontSize: 12 }}
                      onClick={handleResetMode}
                    >
                      <RotateCcw size={12} /> Reset to switch
                    </button>
                  )}
                </div>

                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    fontSize: 12.5,
                    color: "var(--text-dim)",
                    marginTop: 12,
                  }}
                >
                  <strong style={{ color: "#e2e8f0" }}>{activeTypingTarget.title}</strong>
                  <span>
                    {inputMode === "type"
                      ? `${activeTypingTarget.targetLen} chars \u00B7 max ${activeTypingTarget.maxAllowedErrors} errors`
                      : `Local English voice \u00B7 \u2265 ${voiceConfig.accuracyPercent || 85}% words`}
                  </span>
                </div>

                <div
                  className={`passage-preview ${inputMode === "read" ? "read-mode" : ""}`}
                  onCopy={(e) => e.preventDefault()}
                  onCut={(e) => e.preventDefault()}
                  onContextMenu={(e) => e.preventDefault()}
                >
                  {inputMode === "type"
                    ? activeTypingTarget.text.split("").map((ch, idx) => {
                        let cls = "ch-rem";
                        if (idx < typed.length) {
                          cls =
                            typed[idx] === ch || normalize(typed[idx]) === normalize(ch)
                              ? "ch-ok"
                              : "ch-err";
                        } else if (idx === typed.length) {
                          cls = "ch-cur";
                        }
                        return (
                          <span key={idx} className={cls}>
                            {ch}
                          </span>
                        );
                      })
                    : renderVoicePassage()}
                </div>

                {inputMode === "type" ? (
                  <>
                    <textarea
                      className="textarea"
                      style={{ fontFamily: '"JetBrains Mono", Consolas, monospace' }}
                      value={typed}
                      onChange={(e) => setTyped(e.target.value)}
                      onPaste={(e) => e.preventDefault()}
                      onDrop={(e) => e.preventDefault()}
                      onKeyDown={(e) => {
                        if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                          handleSubmitTyping();
                        }
                      }}
                      placeholder="Type the text above (auto-unlocks once full length is typed)..."
                      autoFocus
                      spellCheck={false}
                    />

                    <div
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        fontSize: 12.5,
                        color: "var(--text-dim)",
                        marginTop: 8,
                      }}
                    >
                      <span>
                        {typed.length} / {activeTypingTarget.targetLen} characters
                      </span>
                      {stats && typed.length > 0 && (
                        <span
                          style={{
                            fontWeight: 600,
                            color: stats.passes ? "var(--ok)" : "var(--warn)",
                          }}
                        >
                          {stats.passes && stats.typedFullLength
                            ? `Auto-unlocking +${minutes} min...`
                            : stats.passes
                              ? `Finish remaining chars to auto-unlock (${stats.acc.toFixed(1)}%)`
                              : `${stats.acc.toFixed(1)}% accuracy (${stats.dist} errors)`}
                        </span>
                      )}
                    </div>
                  </>
                ) : (
                  <>
                    <div className="voice-panel">
                      {!modelReady ? (
                        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                          <div style={{ fontSize: 13, color: "#cbd5e1", lineHeight: 1.5 }}>
                            <strong>One-time local English voice bundle (~63 MB)</strong>
                            <br />
                            Runs 100% offline with dynamic Neural G2P + PanPhon phonetic matching.
                          </div>
                          <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                            <button
                              type="button"
                              className="btn btn-primary"
                              disabled={modelDownloading}
                              onClick={handleDownloadModel}
                            >
                              <Download size={14} />
                              {modelDownloading
                                ? voiceStatus?.model.phase === "extracting"
                                  ? "Extracting..."
                                  : `Downloading ${Math.round(voiceStatus?.model.percent ?? 0)}%...`
                                : "Download Voice Bundle (~63 MB)"}
                            </button>
                            {voiceStatus?.model.error && (
                              <span style={{ fontSize: 12, color: "var(--danger)" }}>
                                {voiceStatus.model.error}
                              </span>
                            )}
                          </div>
                          {modelDownloading && (
                            <div className="vu-track">
                              <div
                                className="vu-fill"
                                style={{ width: `${Math.round(voiceStatus?.model.percent ?? 0)}%` }}
                              />
                            </div>
                          )}
                        </div>
                      ) : (
                        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                          <div
                            style={{
                              display: "flex",
                              alignItems: "center",
                              justifyContent: "space-between",
                              gap: 10,
                              flexWrap: "wrap",
                            }}
                          >
                            <button
                              type="button"
                              className={`btn ${voiceListening ? "btn-danger" : "btn-primary"}`}
                              onClick={voiceListening ? handleStopVoice : handleStartVoice}
                            >
                              {voiceListening ? (
                                <>
                                  <MicOff size={14} /> Stop Microphone
                                </>
                              ) : (
                                <>
                                  <Mic size={14} /> Start Reading
                                </>
                              )}
                            </button>

                            <select
                              className="select-input"
                              style={{ maxWidth: 280, padding: "7px 10px", fontSize: 12.5 }}
                              value={selectedDeviceId}
                              disabled={voiceListening}
                              onChange={(e) => handleDeviceChange(e.target.value)}
                            >
                              <option value="auto">Auto (Communications device first)</option>
                              <option value="default">System Default Microphone</option>
                              {(voiceStatus?.devices ?? []).map((d) => {
                                const tags: string[] = [];
                                if (d.isDefaultCommunications) tags.push("Comm");
                                if (d.isDefaultConsole) tags.push("Default");
                                return (
                                  <option key={d.id} value={d.id}>
                                    {tags.length ? `${d.name} [${tags.join(", ")}]` : d.name}
                                  </option>
                                );
                              })}
                            </select>
                          </div>

                          <div style={{ display: "flex", alignItems: "center", gap: 10, fontSize: 12, color: "var(--text-dim)" }}>
                            <span>
                              {voiceListening
                                ? voiceDeviceLabel
                                  ? `Listening: ${voiceDeviceLabel}`
                                  : "Listening..."
                                : "Mic idle"}
                            </span>
                            <div className="vu-track" style={{ flex: 1 }}>
                              <div
                                className="vu-fill"
                                style={{ width: `${Math.min(100, Math.round(voiceLevel * 100))}%` }}
                              />
                            </div>
                          </div>

                          <div style={{ fontSize: 12.5, color: "var(--text-dim)" }}>
                            {voiceProgress?.recentHeard ? (
                              <>
                                <strong style={{ color: "#cbd5e1" }}>Heard:</strong>{" "}
                                {voiceProgress.recentHeard}
                              </>
                            ) : (
                              "Click Start Reading and speak naturally — auto-unlocks as soon as you finish."
                            )}
                          </div>
                        </div>
                      )}
                    </div>

                    <div
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        fontSize: 12.5,
                        color: "var(--text-dim)",
                        marginTop: 8,
                      }}
                    >
                      <span>
                        {voiceProgress
                          ? `${voiceProgress.matchedWords} / ${voiceProgress.totalWords} words matched`
                          : "Ready to read aloud"}
                      </span>
                      <span
                        style={{
                          fontWeight: 600,
                          color: voiceProgress?.passed
                            ? "var(--ok)"
                            : voiceProgress?.reachedEnd
                              ? "var(--danger)"
                              : "var(--text-dim)",
                        }}
                      >
                        {voiceProgress
                          ? `${voiceProgress.accuracyPercent.toFixed(0)}% matched (need \u2265 ${voiceProgress.requiredAccuracyPercent}%)`
                          : `Forgiving target: \u2265 ${voiceConfig.accuracyPercent || 85}% words`}
                      </span>
                    </div>
                  </>
                )}
              </>
            )}

            {!mcqWon && (
              <div style={{ marginTop: 18 }}>
                <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 8 }}>
                  Time to add (auto-unlocks on completion, max 5 min)
                </div>
                <div style={{ display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
                  {INCREMENTS.map((m) => (
                    <button
                      key={m}
                      type="button"
                      className={`btn ${minutes === m ? "btn-primary" : ""}`}
                      style={{ padding: "6px 12px", fontSize: 12.5 }}
                      onClick={() => setMinutes(m)}
                    >
                      +{m} min
                    </button>
                  ))}
                </div>
              </div>
            )}

            {errorMsg && (
              <div
                style={{
                  marginTop: 14,
                  padding: "10px 13px",
                  borderRadius: 10,
                  background: "var(--danger-bg)",
                  border: "1px solid rgba(251, 113, 133, 0.35)",
                  color: "#fecdd3",
                  fontSize: 12.5,
                }}
              >
                {errorMsg}
              </div>
            )}

            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginTop: 20,
              }}
            >
              <span style={{ fontSize: 12, color: "var(--text-dim)" }}>
                {activeTypingTarget
                  ? inputMode === "read"
                    ? `Auto-unlocks +${minutes} min when finished reading`
                    : `Auto-unlocks +${minutes} min at full length (or Ctrl + Enter)`
                  : "Complete this question to advance to the next one"}
              </span>
              <div style={{ display: "flex", gap: 8 }}>
                {remainingSeconds && remainingSeconds > 0 && (
                  <button
                    className="btn"
                    onClick={() => {
                      api.stopVoiceReading(challengeIdRef.current).catch(() => {});
                      onClose();
                    }}
                  >
                    Done
                  </button>
                )}
                {mcqWon ? (
                  <button className="btn btn-primary" onClick={() => loadFresh(true)}>
                    <Plus size={15} /> Next Challenge (+5 min)
                  </button>
                ) : challenge.kind === "mcq" && !mcqResult ? (
                  <button
                    className="btn btn-primary"
                    disabled={
                      submitting ||
                      selectedOptions.length !== Math.max(1, challenge.correctCount || 1)
                    }
                    onClick={handleSubmitMcq}
                  >
                    <CheckCircle2 size={15} />
                    {submitting ? "Checking..." : `Submit Answer (+${minutes} min)`}
                  </button>
                ) : inputMode === "type" ? (
                  <button
                    className="btn btn-primary"
                    disabled={
                      submitting ||
                      !activeTypingTarget ||
                      typed.length < Math.floor(activeTypingTarget.targetLen * 0.8)
                    }
                    onClick={handleSubmitTyping}
                  >
                    <Plus size={15} />
                    {submitting ? "Checking..." : `Add +${minutes} min`}
                  </button>
                ) : null}
              </div>
            </div>
          </>
        ) : (
          <p style={{ color: "var(--text-dim)", fontSize: 13 }}>
            {errorMsg || "Loading challenge..."}
          </p>
        )}
      </div>
    </div>
  );
}
