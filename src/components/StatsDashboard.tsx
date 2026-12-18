import { useCallback, useEffect, useMemo, useState } from "react";
import {
  BarChart3,
  Copy,
  Check,
  ChevronDown,
  ChevronRight,
  FileText,
  Filter,
  RotateCcw,
  TrendingUp,
  AlertCircle,
} from "lucide-react";
import { api } from "../api";
import type { DailyStatPoint, GroupStats, McqStatsReport, QuestionStat } from "../types";

interface Props {
  totalAttemptsHint: number;
  questionCount: number;
  onNotify: (kind: "ok" | "error", text: string) => void;
  onStatsReset: () => void;
}

const TIMEFRAMES: { label: string; days: number }[] = [
  { label: "14d", days: 14 },
  { label: "30d", days: 30 },
  { label: "90d", days: 90 },
  { label: "All", days: 0 },
];

const MIN_ATTEMPT_OPTIONS = [1, 2, 3, 5];
const TOP_N_OPTIONS = [10, 20, 50, 0];

function formatPct(val: number | null | undefined): string {
  if (val === null || val === undefined) return "—";
  return `${val.toFixed(1)}%`;
}

function pctColor(val: number | null | undefined): string {
  if (val === null || val === undefined) return "var(--text-dim)";
  if (val >= 80) return "var(--ok)";
  if (val >= 60) return "var(--warn)";
  return "var(--danger)";
}

function formatShortDate(iso: string): string {
  const parts = iso.split("-").map(Number);
  if (parts.length !== 3) return iso;
  const d = new Date(parts[0], parts[1] - 1, parts[2]);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function formatLongDate(iso: string): string {
  const parts = iso.split("-").map(Number);
  if (parts.length !== 3) return iso;
  const d = new Date(parts[0], parts[1] - 1, parts[2]);
  return d.toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
}

function escapeXmlText(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function formatTypeTollLine(q: QuestionStat): string {
  const opts = q.options
    .map((o) =>
      o.correct
        ? `<a correct="true">${escapeXmlText(o.text)}</a>`
        : `<a>${escapeXmlText(o.text)}</a>`
    )
    .join("");
  return `<question>${escapeXmlText(q.question)}</question>${opts}<explanation>${escapeXmlText(
    q.explanation
  )}</explanation>`;
}

function formatStudySheet(questions: QuestionStat[]): string {
  return questions
    .map((q, i) => {
      const correctAnswers = q.options
        .filter((o) => o.correct)
        .map((o) => `  - ${o.text}`)
        .join("\n");
      return [
        `${i + 1}. [${q.group}] (${q.incorrectAttempts}/${q.totalAttempts} wrong • ${q.missRatePct.toFixed(
          1
        )}% miss rate)`,
        `Q: ${q.question}`,
        `Correct answer(s):\n${correctAnswers}`,
        `Explanation: ${q.explanation}`,
      ].join("\n");
    })
    .join("\n\n---\n\n");
}

function DailyTrendChart({ series }: { series: DailyStatPoint[] }) {
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);

  const width = 760;
  const height = 230;
  const padLeft = 40;
  const padRight = 14;
  const padTop = 14;
  const padBottom = 30;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  const n = Math.max(1, series.length);
  const stepX = plotW / n;
  const barW = Math.max(3, Math.min(26, stepX * 0.56));

  const yForPct = (pct: number) => padTop + plotH - (Math.max(0, Math.min(100, pct)) / 100) * plotH;
  const xForIdx = (i: number) => padLeft + stepX * i + stepX / 2;

  const hasAnyData = series.some((d) => d.total > 0 || d.rolling7dTotal > 0);

  // Build contiguous polyline segments for 7-day moving average
  const lineSegments = useMemo(() => {
    const segs: { x: number; y: number; idx: number }[][] = [];
    let current: { x: number; y: number; idx: number }[] = [];
    series.forEach((pt, idx) => {
      if (pt.rolling7dPct !== null) {
        current.push({ x: xForIdx(idx), y: yForPct(pt.rolling7dPct), idx });
      } else if (current.length > 0) {
        segs.push(current);
        current = [];
      }
    });
    if (current.length > 0) segs.push(current);
    return segs;
  }, [series, stepX]);

  // Pick evenly spaced X-axis labels (max ~7 labels)
  const xLabelIndices = useMemo(() => {
    if (series.length === 0) return new Set<number>();
    const maxLabels = 7;
    const step = Math.max(1, Math.ceil((series.length - 1) / (maxLabels - 1)));
    const set = new Set<number>();
    for (let i = 0; i < series.length; i += step) set.add(i);
    set.add(series.length - 1);
    return set;
  }, [series.length]);

  const activePoint =
    hoveredIdx !== null && hoveredIdx >= 0 && hoveredIdx < series.length
      ? series[hoveredIdx]
      : series.length > 0
      ? series[series.length - 1]
      : null;

  return (
    <div>
      <div className="chart-readout">
        {activePoint ? (
          <>
            <span className="chart-readout-date">
              {formatLongDate(activePoint.date)}
              {hoveredIdx === null ? " (Latest)" : ""}
            </span>
            <span className="chart-readout-sep">&middot;</span>
            <span>
              Daily:{" "}
              <strong style={{ color: pctColor(activePoint.dailyPct) }}>
                {activePoint.total > 0
                  ? `${formatPct(activePoint.dailyPct)} (${activePoint.correct}/${activePoint.total})`
                  : "No attempts"}
              </strong>
            </span>
            <span className="chart-readout-sep">&middot;</span>
            <span>
              7-Day Avg:{" "}
              <strong style={{ color: "#38bdf8" }}>
                {activePoint.rolling7dTotal > 0
                  ? `${formatPct(activePoint.rolling7dPct)} (${activePoint.rolling7dCorrect}/${activePoint.rolling7dTotal})`
                  : "—"}
              </strong>
            </span>
          </>
        ) : (
          <span>No data in selected range</span>
        )}
      </div>

      {!hasAnyData ? (
        <div className="empty-state" style={{ padding: "28px 16px" }}>
          No multiple-choice attempts recorded in this period yet. Answer a question to start
          building your daily accuracy &amp; 7-day trend.
        </div>
      ) : (
        <div className="chart-wrap">
          <svg
            viewBox={`0 0 ${width} ${height}`}
            className="stats-svg"
            onMouseLeave={() => setHoveredIdx(null)}
            role="img"
            aria-label="Daily correct percentage and 7-day moving average chart"
          >
            {/* Horizontal grid lines */}
            {[0, 25, 50, 75, 100].map((tick) => {
              const y = yForPct(tick);
              return (
                <g key={tick}>
                  <line
                    x1={padLeft}
                    x2={width - padRight}
                    y1={y}
                    y2={y}
                    stroke={tick === 0 ? "#334155" : "#1e293b"}
                    strokeDasharray={tick === 0 ? undefined : "3 4"}
                    strokeWidth={1}
                  />
                  <text
                    x={padLeft - 8}
                    y={y + 4}
                    textAnchor="end"
                    fill="#64748b"
                    fontSize={10.5}
                  >
                    {tick}%
                  </text>
                </g>
              );
            })}

            {/* Hover column highlight */}
            {hoveredIdx !== null && (
              <rect
                x={padLeft + hoveredIdx * stepX}
                y={padTop}
                width={stepX}
                height={plotH}
                fill="rgba(148, 163, 184, 0.08)"
              />
            )}

            {/* Daily accuracy bars */}
            {series.map((pt, idx) => {
              const cx = xForIdx(idx);
              if (pt.dailyPct === null) {
                return (
                  <line
                    key={pt.date}
                    x1={cx - barW / 3}
                    x2={cx + barW / 3}
                    y1={yForPct(0)}
                    y2={yForPct(0)}
                    stroke="#334155"
                    strokeWidth={1.5}
                  />
                );
              }
              const topY = yForPct(pt.dailyPct);
              const barH = Math.max(2, yForPct(0) - topY);
              const isHovered = hoveredIdx === idx;
              const fill =
                pt.dailyPct >= 80
                  ? isHovered
                    ? "rgba(52, 211, 153, 0.78)"
                    : "rgba(52, 211, 153, 0.42)"
                  : pt.dailyPct >= 60
                  ? isHovered
                    ? "rgba(251, 191, 36, 0.78)"
                    : "rgba(251, 191, 36, 0.42)"
                  : isHovered
                  ? "rgba(251, 113, 133, 0.78)"
                  : "rgba(251, 113, 133, 0.45)";
              return (
                <rect
                  key={pt.date}
                  x={cx - barW / 2}
                  y={topY}
                  width={barW}
                  height={barH}
                  rx={Math.min(4, barW / 2)}
                  fill={fill}
                />
              );
            })}

            {/* 7-day moving average line */}
            {lineSegments.map((seg, sIdx) => {
              if (seg.length === 1) {
                return (
                  <circle
                    key={`single-${sIdx}`}
                    cx={seg[0].x}
                    cy={seg[0].y}
                    r={3.5}
                    fill="#38bdf8"
                    stroke="#0a0d16"
                    strokeWidth={1.5}
                  />
                );
              }
              const d = seg
                .map((p, i) => `${i === 0 ? "M" : "L"} ${p.x.toFixed(1)} ${p.y.toFixed(1)}`)
                .join(" ");
              return (
                <path
                  key={`seg-${sIdx}`}
                  d={d}
                  fill="none"
                  stroke="#38bdf8"
                  strokeWidth={2.5}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              );
            })}

            {/* Dots on 7-day line for days with attempts or hovered day */}
            {series.map((pt, idx) => {
              if (pt.rolling7dPct === null) return null;
              const isHovered = hoveredIdx === idx;
              if (!isHovered && (series.length > 35 || pt.total === 0)) return null;
              return (
                <circle
                  key={`dot-${pt.date}`}
                  cx={xForIdx(idx)}
                  cy={yForPct(pt.rolling7dPct)}
                  r={isHovered ? 5 : 3}
                  fill={isHovered ? "#e0f2fe" : "#38bdf8"}
                  stroke="#0a0d16"
                  strokeWidth={1.5}
                />
              );
            })}

            {/* X-axis labels */}
            {series.map((pt, idx) => {
              if (!xLabelIndices.has(idx)) return null;
              return (
                <text
                  key={`xl-${pt.date}`}
                  x={xForIdx(idx)}
                  y={height - 8}
                  textAnchor="middle"
                  fill="#64748b"
                  fontSize={10.5}
                >
                  {formatShortDate(pt.date)}
                </text>
              );
            })}

            {/* Invisible hover hit targets */}
            {series.map((pt, idx) => (
              <rect
                key={`hit-${pt.date}`}
                x={padLeft + idx * stepX}
                y={padTop}
                width={stepX}
                height={plotH + padBottom}
                fill="transparent"
                style={{ cursor: "crosshair" }}
                onMouseEnter={() => setHoveredIdx(idx)}
              />
            ))}
          </svg>
        </div>
      )}
    </div>
  );
}

export function StatsDashboard({
  totalAttemptsHint,
  questionCount,
  onNotify,
  onStatsReset,
}: Props) {
  const [selectedGroup, setSelectedGroup] = useState<string | null>(null);
  const [days, setDays] = useState<number>(30);
  const [report, setReport] = useState<McqStatsReport | null>(null);
  const [loading, setLoading] = useState(true);

  // Weakest-questions generator controls
  const [minAttempts, setMinAttempts] = useState<number>(1);
  const [sortBy, setSortBy] = useState<"missRate" | "wrongCount">("missRate");
  const [topN, setTopN] = useState<number>(20);
  const [onlyMissed, setOnlyMissed] = useState<boolean>(true);
  const [expandedQid, setExpandedQid] = useState<string | null>(null);
  const [showExportPanel, setShowExportPanel] = useState<boolean>(false);
  const [exportFormat, setExportFormat] = useState<"typetoll" | "study">("typetoll");
  const [copiedMode, setCopiedMode] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);

  const loadReport = useCallback(async () => {
    try {
      const data = await api.getMcqStats(selectedGroup, days);
      setReport(data);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setLoading(false);
    }
  }, [selectedGroup, days, onNotify]);

  useEffect(() => {
    loadReport();
  }, [loadReport, totalAttemptsHint, questionCount]);

  // If the selected group disappeared after a delete/reset, fall back to All Groups
  useEffect(() => {
    if (
      selectedGroup &&
      report &&
      !report.groups.some((g) => g.group === selectedGroup)
    ) {
      setSelectedGroup(null);
    }
  }, [selectedGroup, report]);

  useEffect(() => {
    setConfirmReset(false);
  }, [selectedGroup]);

  const activeScope: GroupStats | null = useMemo(() => {
    if (!report) return null;
    if (!selectedGroup) return report.overall;
    return report.groups.find((g) => g.group === selectedGroup) ?? report.overall;
  }, [report, selectedGroup]);

  const weakestQuestions = useMemo(() => {
    if (!report) return [];
    let list = report.questionStats.filter((q) => {
      if (q.totalAttempts < minAttempts) return false;
      if (onlyMissed && q.incorrectAttempts === 0) return false;
      return true;
    });
    list = [...list].sort((a, b) => {
      if (sortBy === "wrongCount") {
        return (
          b.incorrectAttempts - a.incorrectAttempts ||
          b.missRatePct - a.missRatePct ||
          b.totalAttempts - a.totalAttempts
        );
      }
      return (
        b.missRatePct - a.missRatePct ||
        b.incorrectAttempts - a.incorrectAttempts ||
        b.totalAttempts - a.totalAttempts
      );
    });
    if (topN > 0) {
      list = list.slice(0, topN);
    }
    return list;
  }, [report, minAttempts, onlyMissed, sortBy, topN]);

  const generatedExportText = useMemo(() => {
    if (weakestQuestions.length === 0) return "";
    if (exportFormat === "typetoll") {
      return weakestQuestions.map(formatTypeTollLine).join("\n");
    }
    return formatStudySheet(weakestQuestions);
  }, [weakestQuestions, exportFormat]);

  const weakUnder60Count = useMemo(() => {
    if (!report) return 0;
    return report.questionStats.filter((q) => q.accuracyPct < 60).length;
  }, [report]);

  const copyText = async (text: string, label: string, key: string) => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopiedMode(key);
      onNotify("ok", label);
      setTimeout(() => setCopiedMode((prev) => (prev === key ? null : prev)), 2200);
    } catch {
      onNotify("error", "Could not copy to clipboard — open Generate List to copy manually.");
    }
  };

  const handleResetStats = async () => {
    if (!confirmReset) {
      setConfirmReset(true);
      return;
    }
    setConfirmReset(false);
    try {
      const removed = await api.resetMcqStats(selectedGroup);
      onNotify(
        "ok",
        selectedGroup
          ? `Cleared ${removed} attempt${removed === 1 ? "" : "s"} for "${selectedGroup}"`
          : `Cleared all ${removed} recorded attempt${removed === 1 ? "" : "s"}`
      );
      onStatsReset();
      loadReport();
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  if (loading && !report) {
    return (
      <section>
        <div className="panel-header">
          <div>
            <h1>Question Statistics</h1>
            <p>Loading statistics...</p>
          </div>
        </div>
      </section>
    );
  }

  const delta7d =
    activeScope &&
    activeScope.last7dPct !== null &&
    activeScope.accuracyPct !== null
      ? activeScope.last7dPct - activeScope.accuracyPct
      : null;

  return (
    <section>
      <div className="panel-header">
        <div>
          <h1>Question Statistics</h1>
          <p>
            Correct/incorrect accuracy by group, daily performance with a 7-day moving average,
            and your most missed questions for targeted review.
          </p>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <Filter size={14} color="var(--text-dim)" />
            <select
              className="select-input"
              aria-label="Filter statistics by group"
              value={selectedGroup ?? ""}
              onChange={(e) => setSelectedGroup(e.target.value || null)}
            >
              <option value="">
                All Groups ({report?.overall.totalAttempts ?? 0} attempts)
              </option>
              {(report?.groups ?? []).map((g) => (
                <option key={g.group} value={g.group}>
                  {g.group} ({g.totalAttempts} attempt{g.totalAttempts === 1 ? "" : "s"})
                </option>
              ))}
            </select>
          </div>

          {(activeScope?.totalAttempts ?? 0) > 0 && (
            <button
              className="btn btn-danger"
              style={{ padding: "8px 12px", fontSize: 12.5 }}
              onClick={handleResetStats}
            >
              <RotateCcw size={13} />
              {confirmReset
                ? selectedGroup
                  ? `Confirm Reset "${selectedGroup}"?`
                  : "Confirm Reset All?"
                : selectedGroup
                ? "Reset Group Stats"
                : "Reset Stats"}
            </button>
          )}
        </div>
      </div>

      {/* KPI Summary Cards */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">
            Overall Accuracy{selectedGroup ? ` • ${selectedGroup}` : ""}
          </div>
          <div className="kpi-value" style={{ color: pctColor(activeScope?.accuracyPct) }}>
            {formatPct(activeScope?.accuracyPct)}
          </div>
          <div className="kpi-sub">
            {activeScope && activeScope.totalAttempts > 0 ? (
              <>
                {activeScope.correctAttempts} right &middot; {activeScope.incorrectAttempts} wrong (
                {formatPct(activeScope.incorrectPct)} miss)
              </>
            ) : (
              "No attempts recorded yet"
            )}
          </div>
          {activeScope && activeScope.totalAttempts > 0 && (
            <div className="mini-bar" style={{ marginTop: 10 }}>
              <div
                className="mini-bar-ok"
                style={{ width: `${activeScope.accuracyPct ?? 0}%` }}
              />
            </div>
          )}
        </div>

        <div className="kpi-card">
          <div className="kpi-label">7-Day Moving Avg</div>
          <div
            className="kpi-value"
            style={{
              color:
                activeScope?.last7dPct !== null && activeScope?.last7dPct !== undefined
                  ? "#38bdf8"
                  : "var(--text-dim)",
            }}
          >
            {formatPct(activeScope?.last7dPct)}
          </div>
          <div className="kpi-sub">
            {activeScope && activeScope.last7dAttempts > 0 ? (
              <>
                {activeScope.last7dCorrect} / {activeScope.last7dAttempts} in last 7 days
                {delta7d !== null && Math.abs(delta7d) >= 0.1 && (
                  <span
                    style={{
                      marginLeft: 6,
                      fontWeight: 600,
                      color: delta7d >= 0 ? "var(--ok)" : "var(--danger)",
                    }}
                  >
                    ({delta7d >= 0 ? "+" : ""}
                    {delta7d.toFixed(1)}% vs all-time)
                  </span>
                )}
              </>
            ) : (
              "No attempts in last 7 days"
            )}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">Today&apos;s Accuracy</div>
          <div className="kpi-value" style={{ color: pctColor(activeScope?.todayPct) }}>
            {formatPct(activeScope?.todayPct)}
          </div>
          <div className="kpi-sub">
            {activeScope && activeScope.todayAttempts > 0
              ? `${activeScope.todayCorrect} / ${activeScope.todayAttempts} answered today`
              : "No attempts today yet"}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">Question Coverage</div>
          <div className="kpi-value">
            {activeScope?.attemptedQuestionCount ?? 0}
            <span style={{ fontSize: 15, fontWeight: 500, color: "var(--text-dim)" }}>
              {" "}
              / {activeScope?.questionCount ?? 0}
            </span>
          </div>
          <div className="kpi-sub">
            {activeScope && activeScope.questionCount > 0
              ? `${Math.round(
                  (activeScope.attemptedQuestionCount / activeScope.questionCount) * 100
                )}% seen${weakUnder60Count > 0 ? ` • ${weakUnder60Count} under 60%` : ""}`
              : "Add MC questions to begin"}
          </div>
        </div>
      </div>

      {/* Daily Correct % + 7-Day Moving Average Chart */}
      <div className="card">
        <div className="stats-card-header">
          <div>
            <div className="stats-card-title">
              <TrendingUp size={16} color="#38bdf8" />
              Daily Correct % &amp; 7-Day Moving Average
              {selectedGroup && <span className="group-pill">{selectedGroup}</span>}
            </div>
            <div className="item-sub" style={{ marginTop: 3 }}>
              Bars show daily accuracy; the blue line tracks your trailing 7-day rolling accuracy.
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
            <div className="chart-legend">
              <span className="legend-item">
                <span className="legend-swatch bar" /> Daily %
              </span>
              <span className="legend-item">
                <span className="legend-swatch line" /> 7-Day Avg
              </span>
            </div>
            <div className="segmented">
              {TIMEFRAMES.map((tf) => (
                <button
                  key={tf.label}
                  type="button"
                  className={`seg-btn ${days === tf.days ? "active" : ""}`}
                  onClick={() => setDays(tf.days)}
                >
                  {tf.label}
                </button>
              ))}
            </div>
          </div>
        </div>

        <DailyTrendChart series={report?.dailySeries ?? []} />
      </div>

      {/* Accuracy by Group Table */}
      <div className="card">
        <div className="stats-card-header" style={{ marginBottom: 12 }}>
          <div>
            <div className="stats-card-title">
              <BarChart3 size={16} color="var(--accent-hover)" />
              Performance by Group
            </div>
            <div className="item-sub" style={{ marginTop: 3 }}>
              Click any group to filter the chart and weakest questions list.
            </div>
          </div>
          {selectedGroup && (
            <button
              type="button"
              className="btn"
              style={{ padding: "5px 11px", fontSize: 12 }}
              onClick={() => setSelectedGroup(null)}
            >
              Show All Groups
            </button>
          )}
        </div>

        {!report || report.groups.length === 0 ? (
          <div className="empty-state" style={{ padding: "24px 16px" }}>
            No question groups yet. Bulk import MC questions with a batch/group name or assign a
            group when creating a question.
          </div>
        ) : (
          <div className="stats-table-wrap">
            <table className="stats-table">
              <thead>
                <tr>
                  <th>Group</th>
                  <th>Coverage</th>
                  <th>Attempts</th>
                  <th>Today</th>
                  <th>7-Day Avg</th>
                  <th style={{ minWidth: 190 }}>Correct / Incorrect %</th>
                </tr>
              </thead>
              <tbody>
                {report.groups.map((g) => {
                  const isSelected = selectedGroup === g.group;
                  return (
                    <tr
                      key={g.group}
                      className={isSelected ? "selected" : ""}
                      onClick={() => setSelectedGroup(isSelected ? null : g.group)}
                    >
                      <td>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <span style={{ fontWeight: 600 }}>{g.group}</span>
                          {isSelected && <span className="group-pill">Filtered</span>}
                        </div>
                      </td>
                      <td className="num-cell">
                        {g.attemptedQuestionCount} / {g.questionCount}
                      </td>
                      <td className="num-cell">
                        {g.totalAttempts > 0 ? (
                          <span>
                            <span style={{ color: "var(--ok)" }}>{g.correctAttempts}</span>
                            {" / "}
                            <span>{g.totalAttempts}</span>
                            {g.incorrectAttempts > 0 && (
                              <span style={{ color: "var(--danger)", marginLeft: 5 }}>
                                ({g.incorrectAttempts} wrong)
                              </span>
                            )}
                          </span>
                        ) : (
                          <span style={{ color: "var(--text-dim)" }}>0</span>
                        )}
                      </td>
                      <td className="num-cell" style={{ color: pctColor(g.todayPct), fontWeight: 600 }}>
                        {formatPct(g.todayPct)}
                      </td>
                      <td
                        className="num-cell"
                        style={{
                          color: g.last7dPct !== null ? "#38bdf8" : "var(--text-dim)",
                          fontWeight: 600,
                        }}
                      >
                        {formatPct(g.last7dPct)}
                      </td>
                      <td>
                        {g.totalAttempts > 0 ? (
                          <div>
                            <div
                              style={{
                                display: "flex",
                                justifyContent: "space-between",
                                fontSize: 12,
                                marginBottom: 4,
                              }}
                            >
                              <span style={{ color: pctColor(g.accuracyPct), fontWeight: 600 }}>
                                {formatPct(g.accuracyPct)} right
                              </span>
                              <span style={{ color: "var(--danger)" }}>
                                {formatPct(g.incorrectPct)} wrong
                              </span>
                            </div>
                            <div className="mini-bar">
                              <div
                                className="mini-bar-ok"
                                style={{ width: `${g.accuracyPct ?? 0}%` }}
                              />
                            </div>
                          </div>
                        ) : (
                          <span style={{ color: "var(--text-dim)", fontSize: 12 }}>
                            No attempts yet
                          </span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Most Missed Questions & Export List Generator */}
      <div className="card">
        <div className="stats-card-header" style={{ marginBottom: 12 }}>
          <div>
            <div className="stats-card-title">
              <AlertCircle size={16} color="var(--danger)" />
              Most Missed Questions
              {selectedGroup && <span className="group-pill">{selectedGroup}</span>}
            </div>
            <div className="item-sub" style={{ marginTop: 3 }}>
              Once you&apos;ve seen questions a few times, raise the minimum attempts filter and
              generate a focused review list of the ones you miss the most.
            </div>
          </div>

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn"
              style={{ padding: "7px 12px", fontSize: 12.5 }}
              disabled={weakestQuestions.length === 0}
              onClick={() =>
                copyText(
                  weakestQuestions.map(formatTypeTollLine).join("\n"),
                  `Copied ${weakestQuestions.length} question${
                    weakestQuestions.length === 1 ? "" : "s"
                  } in Type Toll import format`,
                  "quick-copy"
                )
              }
            >
              {copiedMode === "quick-copy" ? <Check size={14} color="var(--ok)" /> : <Copy size={14} />}
              Copy Import Lines
            </button>
            <button
              type="button"
              className="btn btn-primary"
              style={{ padding: "7px 13px", fontSize: 12.5 }}
              disabled={weakestQuestions.length === 0}
              onClick={() => setShowExportPanel((v) => !v)}
            >
              <FileText size={14} />
              {showExportPanel ? "Hide Generated List" : `Generate List (${weakestQuestions.length})`}
            </button>
          </div>
        </div>

        {/* Filter toolbar */}
        <div className="weak-toolbar">
          <div className="weak-control">
            <span className="weak-control-label">Min attempts:</span>
            <div className="segmented">
              {MIN_ATTEMPT_OPTIONS.map((m) => (
                <button
                  key={m}
                  type="button"
                  className={`seg-btn ${minAttempts === m ? "active" : ""}`}
                  onClick={() => setMinAttempts(m)}
                >
                  {m}+
                </button>
              ))}
            </div>
          </div>

          <div className="weak-control">
            <span className="weak-control-label">Rank by:</span>
            <div className="segmented">
              <button
                type="button"
                className={`seg-btn ${sortBy === "missRate" ? "active" : ""}`}
                onClick={() => setSortBy("missRate")}
              >
                Highest Miss %
              </button>
              <button
                type="button"
                className={`seg-btn ${sortBy === "wrongCount" ? "active" : ""}`}
                onClick={() => setSortBy("wrongCount")}
              >
                Most Wrong
              </button>
            </div>
          </div>

          <div className="weak-control">
            <span className="weak-control-label">Limit:</span>
            <div className="segmented">
              {TOP_N_OPTIONS.map((n) => (
                <button
                  key={n}
                  type="button"
                  className={`seg-btn ${topN === n ? "active" : ""}`}
                  onClick={() => setTopN(n)}
                >
                  {n === 0 ? "All" : `Top ${n}`}
                </button>
              ))}
            </div>
          </div>

          <label className="weak-checkbox">
            <input
              type="checkbox"
              checked={onlyMissed}
              onChange={(e) => setOnlyMissed(e.target.checked)}
            />
            Only missed (&ge; 1 wrong)
          </label>
        </div>

        {/* Export drawer */}
        {showExportPanel && weakestQuestions.length > 0 && (
          <div className="export-drawer">
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                gap: 10,
                flexWrap: "wrap",
                marginBottom: 10,
              }}
            >
              <div className="segmented">
                <button
                  type="button"
                  className={`seg-btn ${exportFormat === "typetoll" ? "active" : ""}`}
                  onClick={() => setExportFormat("typetoll")}
                >
                  Type Toll Format (1 per line)
                </button>
                <button
                  type="button"
                  className={`seg-btn ${exportFormat === "study" ? "active" : ""}`}
                  onClick={() => setExportFormat("study")}
                >
                  Readable Study Sheet
                </button>
              </div>
              <button
                type="button"
                className="btn btn-primary"
                style={{ padding: "6px 12px", fontSize: 12.5 }}
                onClick={() =>
                  copyText(
                    generatedExportText,
                    `Copied ${weakestQuestions.length} weakest question${
                      weakestQuestions.length === 1 ? "" : "s"
                    } to clipboard`,
                    "drawer-copy"
                  )
                }
              >
                {copiedMode === "drawer-copy" ? <Check size={14} /> : <Copy size={14} />}
                Copy to Clipboard
              </button>
            </div>
            <textarea
              className="textarea"
              readOnly
              value={generatedExportText}
              style={{
                minHeight: 165,
                fontFamily: '"JetBrains Mono", Consolas, monospace',
                fontSize: 12,
              }}
              onFocus={(e) => e.currentTarget.select()}
            />
          </div>
        )}

        {/* Ranked list */}
        {weakestQuestions.length === 0 ? (
          <div className="empty-state" style={{ padding: "26px 16px" }}>
            {report && report.questionStats.length > 0 ? (
              <>
                No questions match the current filters (min {minAttempts}+ attempt
                {minAttempts === 1 ? "" : "s"}
                {onlyMissed ? " and at least 1 miss" : ""}). Lower the minimum attempts threshold
                or uncheck &ldquo;Only missed&rdquo; to see more questions.
              </>
            ) : (
              <>
                No attempted MC questions yet. Once you answer questions, your hardest questions
                will automatically be ranked here.
              </>
            )}
          </div>
        ) : (
          <div className="list">
            {weakestQuestions.map((q, idx) => {
              const expanded = expandedQid === q.questionId;
              return (
                <div key={q.questionId} className="weak-item">
                  <button
                    type="button"
                    className="weak-item-btn"
                    onClick={() => setExpandedQid(expanded ? null : q.questionId)}
                  >
                    <div className="weak-rank">#{idx + 1}</div>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div className="weak-q-text">{q.question}</div>
                      <div className="weak-meta-row">
                        <span className="group-pill">{q.group}</span>
                        <span>
                          <strong style={{ color: "var(--danger)" }}>
                            {q.incorrectAttempts} wrong
                          </strong>{" "}
                          &middot;{" "}
                          <strong style={{ color: "var(--ok)" }}>{q.correctAttempts} right</strong>{" "}
                          &middot; {q.totalAttempts} attempt{q.totalAttempts === 1 ? "" : "s"}
                        </span>
                        <span className="recent-dots" title="Recent attempts (oldest to newest)">
                          Recent:{" "}
                          {q.recentResults.map((ok, rIdx) => (
                            <span
                              key={rIdx}
                              className={`res-dot ${ok ? "ok" : "err"}`}
                              title={ok ? "Correct" : "Incorrect"}
                            />
                          ))}
                        </span>
                      </div>
                    </div>

                    <div className="weak-right">
                      <span
                        className="miss-badge"
                        style={{
                          color:
                            q.missRatePct >= 50
                              ? "#fecdd3"
                              : q.missRatePct > 0
                              ? "#fde68a"
                              : "#a7f3d0",
                          background:
                            q.missRatePct >= 50
                              ? "var(--danger-bg)"
                              : q.missRatePct > 0
                              ? "var(--warn-bg)"
                              : "var(--ok-bg)",
                          borderColor:
                            q.missRatePct >= 50
                              ? "rgba(251, 113, 133, 0.35)"
                              : q.missRatePct > 0
                              ? "rgba(251, 191, 36, 0.35)"
                              : "rgba(52, 211, 153, 0.35)",
                        }}
                      >
                        {q.missRatePct.toFixed(0)}% wrong
                      </span>
                      {expanded ? (
                        <ChevronDown size={15} color="var(--text-dim)" />
                      ) : (
                        <ChevronRight size={15} color="var(--text-dim)" />
                      )}
                    </div>
                  </button>

                  {expanded && (
                    <div className="weak-details">
                      <div style={{ display: "flex", flexDirection: "column", gap: 4, marginBottom: 10 }}>
                        {q.options.map((opt, oIdx) => (
                          <div
                            key={oIdx}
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
                        Explanation:
                      </div>
                      <p className="passage-body">{q.explanation}</p>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
