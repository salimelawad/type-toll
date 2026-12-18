export interface BlockedSite {
  id: string;
  pattern: string;
  host: string;
  pathPrefix: string | null;
  createdAt: string;
  batchId?: string | null;
  batchLabel?: string | null;
}

export interface Passage {
  id: string;
  title: string;
  text: string;
  createdAt: string;
  batchId?: string | null;
  batchLabel?: string | null;
}

export interface McqOption {
  text: string;
  correct: boolean;
}

export interface McqQuestion {
  id: string;
  question: string;
  options: McqOption[];
  explanation: string;
  createdAt: string;
  batchId?: string | null;
  batchLabel?: string | null;
}

export interface WatchedBrowser {
  id: string;
  name: string;
  executables: string[];
  enabled: boolean;
}

export interface ConnectedBrowserInfo {
  browserId: string;
  connected: boolean;
  lastSeenAt: string | null;
  extensionVersion: string | null;
}

export interface McqStatsSummary {
  totalAttempts: number;
  totalCorrect: number;
  todayAttempts: number;
  todayCorrect: number;
}

export interface GroupStats {
  group: string;
  questionCount: number;
  attemptedQuestionCount: number;
  totalAttempts: number;
  correctAttempts: number;
  incorrectAttempts: number;
  accuracyPct: number | null;
  incorrectPct: number | null;
  todayAttempts: number;
  todayCorrect: number;
  todayPct: number | null;
  last7dAttempts: number;
  last7dCorrect: number;
  last7dPct: number | null;
}

export interface DailyStatPoint {
  date: string;
  total: number;
  correct: number;
  incorrect: number;
  dailyPct: number | null;
  rolling7dTotal: number;
  rolling7dCorrect: number;
  rolling7dPct: number | null;
}

export interface QuestionStat {
  questionId: string;
  question: string;
  group: string;
  options: McqOption[];
  explanation: string;
  totalAttempts: number;
  correctAttempts: number;
  incorrectAttempts: number;
  accuracyPct: number;
  missRatePct: number;
  recentResults: boolean[];
  lastAnsweredAt: string | null;
}

export interface McqStatsReport {
  today: string;
  selectedGroup: string | null;
  overall: GroupStats;
  groups: GroupStats[];
  dailySeries: DailyStatPoint[];
  questionStats: QuestionStat[];
}

export interface VoiceConfig {
  deviceId: string;
  accuracyPercent: number;
  preferredMode: "type" | "read" | string;
}

export interface AudioInputDevice {
  id: string;
  name: string;
  isDefaultConsole: boolean;
  isDefaultCommunications: boolean;
}

export interface ModelStatus {
  ready: boolean;
  downloading: boolean;
  phase: "missing" | "downloading" | "extracting" | "ready" | "error" | string;
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number;
  error: string | null;
  modelId: string;
  gopReady: boolean;
  gopDownloading: boolean;
  gopPhase: "missing" | "downloading" | "ready" | "error" | string;
  gopPercent: number;
  gopError: string | null;
}

export interface VoiceStatusSnapshot {
  model: ModelStatus;
  devices: AudioInputDevice[];
  activeChallengeId: string | null;
  activeDeviceName: string | null;
  micTestActive: boolean;
}

export type WordStatus = "pending" | "active" | "matched" | "missed";

export interface AlignedWordView {
  index: number;
  startChar: number;
  endChar: number;
  status: WordStatus;
}

export interface AlignmentProgress {
  totalWords: number;
  matchedWords: number;
  missedWords: number;
  cursorIndex: number;
  accuracyPercent: number;
  requiredAccuracyPercent: number;
  reachedEnd: boolean;
  passed: boolean;
  wordStatuses: WordStatus[];
  wordSpans: AlignedWordView[];
  recentHeard: string;
  acousticRescues?: number;
}

export interface StartVoiceReadingResponse {
  deviceName: string;
  progress: AlignmentProgress;
}

export type VoiceEvent =
  | {
      type: "sessionStarted";
      challengeId: string;
      deviceName: string;
      progress: AlignmentProgress;
    }
  | {
      type: "progress";
      challengeId: string;
      level: number;
      progress: AlignmentProgress;
    }
  | {
      type: "autoUnlocked";
      challengeId: string;
      addedMinutes: number;
      remainingSeconds: number | null;
      progress: AlignmentProgress;
    }
  | {
      type: "sessionStopped";
      challengeId: string;
      reason: string;
    }
  | {
      type: "error";
      challengeId: string | null;
      message: string;
    }
  | {
      type: "micTestLevel";
      deviceName: string;
      level: number;
    }
  | {
      type: "modelStatus";
      status: ModelStatus;
    };

export interface AppSnapshot {
  locked: boolean;
  unlockedUntilMs: number | null;
  unlimited: boolean;
  remainingSeconds: number | null;
  lastLockReason: string | null;
  onboardingComplete: boolean;
  autostart: boolean;
  serverPort: number;
  serverListening: boolean;
  serverError: string | null;
  blockedSites: BlockedSite[];
  passages: Passage[];
  mcqQuestions: McqQuestion[];
  mcqStatsSummary: McqStatsSummary;
  watchedBrowsers: WatchedBrowser[];
  connectedBrowsers: ConnectedBrowserInfo[];
  watchdogActive: boolean;
  voiceConfig: VoiceConfig;
}

export interface BulkAddSitesResult {
  added: BlockedSite[];
  skippedDuplicates: string[];
  errors: string[];
}

export interface BulkAddPassagesResult {
  addedCount: number;
  skippedDuplicates: number;
  skippedTooShort: number;
}

export interface BulkAddMcqResult {
  addedCount: number;
  skippedDuplicates: number;
  errors: string[];
}

export type IssuedChallenge =
  | {
      kind: "passage";
      challengeId: string;
      passageTitle: string;
      passageText: string;
      targetLen: number;
      maxAllowedErrors: number;
    }
  | {
      kind: "mcq";
      challengeId: string;
      question: string;
      options: string[];
      correctCount: number;
      groupLabel?: string;
      answeredWrong?: boolean;
      selectedIndices?: number[];
      correctIndices?: number[];
      explanation?: string;
      targetLen?: number;
      maxAllowedErrors?: number;
    };

export interface McqAnswerResult {
  correct: boolean;
  unlocked: boolean;
  addedMinutes: number;
  remainingSeconds: number | null;
  correctIndices: number[];
  explanation: string;
  targetLen: number;
  maxAllowedErrors: number;
}

export interface TypingEvaluation {
  passed: boolean;
  distance: number;
  targetLen: number;
  maxAllowedErrors: number;
  errorRatePercent: number;
}
