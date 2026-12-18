import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSnapshot,
  BlockedSite,
  BulkAddMcqResult,
  BulkAddPassagesResult,
  BulkAddSitesResult,
  IssuedChallenge,
  McqAnswerResult,
  McqOption,
  McqQuestion,
  McqStatsReport,
  ModelStatus,
  Passage,
  StartVoiceReadingResponse,
  TypingEvaluation,
  VoiceConfig,
  VoiceEvent,
  VoiceStatusSnapshot,
} from "./types";

export const api = {
  getSnapshot: () => invoke<AppSnapshot>("get_snapshot"),
  addBlockedSite: (pattern: string) =>
    invoke<BlockedSite>("add_blocked_site", { pattern }),
  addBlockedSitesBulk: (rawInput: string, batchLabel?: string) =>
    invoke<BulkAddSitesResult>("add_blocked_sites_bulk", {
      rawInput,
      batchLabel: batchLabel?.trim() || null,
    }),
  removeBlockedSite: (id: string) =>
    invoke<void>("remove_blocked_site", { id }),
  removeBlockedSiteBatch: (batchId: string) =>
    invoke<number>("remove_blocked_site_batch", { batchId }),
  removeAllBlockedSites: () => invoke<number>("remove_all_blocked_sites"),
  addPassage: (title: string, text: string) =>
    invoke<Passage>("add_passage", { title, text }),
  addPassagesBulk: (rawInput: string, batchLabel?: string) =>
    invoke<BulkAddPassagesResult>("add_passages_bulk", {
      rawInput,
      batchLabel: batchLabel?.trim() || null,
    }),
  updatePassage: (id: string, title: string, text: string) =>
    invoke<Passage>("update_passage", { id, title, text }),
  removePassage: (id: string) => invoke<void>("remove_passage", { id }),
  removePassageBatch: (batchId: string) =>
    invoke<number>("remove_passage_batch", { batchId }),
  removeAllPassages: () => invoke<number>("remove_all_passages"),
  addMcqQuestion: (
    question: string,
    options: McqOption[],
    explanation: string,
    batchLabel?: string
  ) =>
    invoke<McqQuestion>("add_mcq_question", {
      question,
      options,
      explanation,
      batchLabel: batchLabel?.trim() || null,
    }),
  addMcqQuestionsBulk: (rawInput: string, batchLabel?: string) =>
    invoke<BulkAddMcqResult>("add_mcq_questions_bulk", {
      rawInput,
      batchLabel: batchLabel?.trim() || null,
    }),
  removeMcqQuestion: (id: string) => invoke<void>("remove_mcq_question", { id }),
  removeMcqBatch: (batchId: string) =>
    invoke<number>("remove_mcq_batch", { batchId }),
  removeAllMcqQuestions: () => invoke<number>("remove_all_mcq_questions"),
  getMcqStats: (group?: string | null, days = 30) =>
    invoke<McqStatsReport>("get_mcq_stats", {
      group: group?.trim() || null,
      days,
    }),
  resetMcqStats: (group?: string | null) =>
    invoke<number>("reset_mcq_stats", {
      group: group?.trim() || null,
    }),
  setBrowserWatched: (browserId: string, enabled: boolean) =>
    invoke<void>("set_browser_watched", { browserId, enabled }),
  setAutostart: (enabled: boolean) =>
    invoke<void>("set_autostart", { enabled }),
  completeOnboarding: () => invoke<void>("complete_onboarding"),
  lockNow: () => invoke<void>("lock_now"),
  issueChallenge: () => invoke<IssuedChallenge>("issue_challenge"),
  submitMcqAnswer: (
    challengeId: string,
    selectedIndices: number[],
    durationMinutes: number | null
  ) =>
    invoke<McqAnswerResult>("submit_mcq_answer", {
      challengeId,
      selectedIndices,
      durationMinutes,
    }),
  submitChallenge: (
    challengeId: string,
    typedText: string,
    durationMinutes: number | null
  ) =>
    invoke<TypingEvaluation>("submit_challenge", {
      challengeId,
      typedText,
      durationMinutes,
    }),
  openChallengeUrl: () => invoke<void>("open_challenge_url"),
  getVoiceStatus: () => invoke<VoiceStatusSnapshot>("get_voice_status"),
  setVoiceConfig: (opts: {
    deviceId?: string | null;
    accuracyPercent?: number | null;
    preferredMode?: "type" | "read" | null;
  }) =>
    invoke<VoiceConfig>("set_voice_config", {
      deviceId: opts.deviceId ?? null,
      accuracyPercent: opts.accuracyPercent ?? null,
      preferredMode: opts.preferredMode ?? null,
    }),
  downloadVoiceModel: () => invoke<ModelStatus>("download_voice_model"),
  downloadGopModel: () => invoke<ModelStatus>("download_gop_model"),
  startVoiceReading: (challengeId: string, durationMinutes: number | null) =>
    invoke<StartVoiceReadingResponse>("start_voice_reading", {
      challengeId,
      durationMinutes,
    }),
  stopVoiceReading: (challengeId?: string | null) =>
    invoke<void>("stop_voice_reading", { challengeId: challengeId ?? null }),
  startMicTest: () => invoke<string>("start_mic_test"),
  stopMicTest: () => invoke<void>("stop_mic_test"),
  onStateChanged: (cb: () => void): Promise<UnlistenFn> =>
    listen("state-changed", cb),
  onVoiceEvent: (cb: (event: VoiceEvent) => void): Promise<UnlistenFn> =>
    listen<VoiceEvent>("voice-event", (ev) => cb(ev.payload)),
};
