/**
 * @brief Authoritative frontend TypeScript types mirroring Rust IPC contracts.
 * Source of truth: docs/02-iterations/v0.1/ITER-001-selask-mvp/接口契约.md.
 */

export type ErrorCode =
  | "CONFIG_INVALID"
  | "KEY_DECRYPT_FAILED"
  | "PROFILE_NOT_FOUND"
  | "LLM_UNAUTHORIZED"
  | "LLM_RATE_LIMITED"
  | "LLM_TIMEOUT"
  | "LLM_NETWORK"
  | "LLM_UPSTREAM"
  | "LLM_CANCELLED"
  | "ARCHIVE_IO_ERROR"
  | "ARCHIVE_FILE_MISSING"
  | "PET_INVALID_PACK"
  | "PET_NOT_FOUND"
  | "SYSTEM_ERROR";

export interface AppError {
  code: ErrorCode;
  message: string;
  detail: string | null;
}

export type ThemeMode = "system" | "light" | "white" | "dark";
export type ThinkingDepth = "off" | "auto" | "low" | "medium" | "high";
export type ReplyStylePreset = "concise" | "professional" | "analogy" | "bullets" | "custom";
export type PetState = "idle" | "thinking" | "happy" | "error" | "sleep";
export type LlmProtocol = "openai_compat" | "anthropic";
export type ActionKind = "ai" | "search" | "archive";
export type BuiltinPetId = "octo" | "ghost" | "mug" | "tv" | "cloud" | "memo";
export type ResetScope = "actions" | "archive_template";
export type OverlayMode =
  | "action_bar"
  | "bubble_passive"
  | "bubble_interactive"
  | "toast"
  | "pet_menu";
export type PetMenuActionId =
  | "selask_toggle_pause"
  | "selask_open_history"
  | "selask_open_settings"
  | "selask_hide_to_tray"
  | "selask_quit";
export type DrawerTab = "settings" | "history";
export type SettingsSubTab = "pet" | "api" | "actions" | "archive" | "blacklist";
export type CloseReason = "outside_click" | "escape";
export type ToastKind = "ok" | "err" | "warn" | "info";

export interface RunningAppItem {
  processName: string;
  windowTitle: string;
}

export interface PetPosition {
  x: number;
  y: number;
}

export interface ApiProfileView {
  id: string;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  keyMask: string | null;
  keyDecryptFailed: boolean;
  temperature: number | null;
  maxTokens: number | null;
  topP: number | null;
  timeoutSec: number;
  extraParamsJson: string | null;
  thinkingDepth: ThinkingDepth;
}

export interface ApiProfileUpsertInput {
  id: string | null;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;
  model: string;
  apiKey: string | null;
  temperature: number | null;
  maxTokens: number | null;
  topP: number | null;
  timeoutSec: number;
  extraParamsJson: string | null;
  thinkingDepth: ThinkingDepth;
}

export interface ActionItem {
  id: string;
  name: string;
  icon: string;
  kind: ActionKind;
  builtin: boolean;
  enabled: boolean;
  order: number;
  profileId: string | null;
  systemPrompt: string | null;
  userPromptTemplate: string | null;
  urlTemplate: string | null;
}

export interface ArchiveConfig {
  rootDir: string;
  filenameTemplate: string;
  contentTemplate: string;
  annotationProfileId: string | null;
  annotationPrompt: string;
}

export interface GeneralConfigPatch {
  theme?: ThemeMode;
  activePetId?: string;
  defaultProfileId?: string | null;
  selectionPaused?: boolean;
  blacklist?: string[];
  archive?: ArchiveConfig;
  replyStyle?: string;
  customReplyStylePrompt?: string;
}

export interface PetSummary {
  id: string;
  name: string;
  builtin: boolean;
  frames: Record<PetState, string[]> & { hover?: string[] };
  fps: number;
}

export interface AppConfigView {
  version: number;
  isPortable: boolean;
  appDir: string;
  dataDir: string;
  theme: ThemeMode;
  activePetId: string;
  defaultProfileId: string | null;
  petPosition: PetPosition | null;
  selectionPaused: boolean;
  autostartEnabled: boolean;
  blacklist: string[];
  apiProfiles: ApiProfileView[];
  actions: ActionItem[];
  archive: ArchiveConfig;
  replyStyle: string;
  customReplyStylePrompt: string;
}

export interface BootstrapPayload {
  config: AppConfigView;
  pets: PetSummary[];
  petState: PetState;
}

export interface SelectionContext {
  selectionId: string;
  text: string;
  sourceApp: string;
  windowTitle: string;
  sourceUrl: string | null;
  anchorX: number;
  anchorY: number;
  capturedAt: string;
}

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

export interface HistoryEntry {
  id: string;
  savedAt: string;
  filePath: string;
  actionName: string;
  sourceTitle: string;
  quotePreview: string;
  renderedMarkdown: string;
}

export interface ConfigUpdatedEvent {
  config: AppConfigView;
  pets: PetSummary[];
}

export interface PetStatusEvent {
  state: PetState;
}

export interface HistoryUpdatedEvent {
  entry: HistoryEntry;
}

export interface ShowActionBarEvent {
  selection: SelectionContext;
}

export interface ShowToastEvent {
  message: string;
  kind?: ToastKind;
}

export interface RequestCloseEvent {
  reason: CloseReason;
}

export interface DrawerOpenEvent {
  tab: DrawerTab;
  subTab: SettingsSubTab | null;
}

export interface LlmChunkEvent {
  requestId: string;
  delta: string;
}

export interface LlmDoneEvent {
  requestId: string;
  finishReason: string | null;
}

export interface LlmErrorEvent {
  requestId: string;
  error: AppError;
}

export const EVENT_NAMES = {
  CONFIG_UPDATED: "state:config-updated",
  PET_STATUS: "state:pet-status",
  HISTORY_UPDATED: "state:history-updated",
  SHOW_ACTION_BAR: "overlay:show-action-bar",
  SHOW_TOAST: "overlay:show-toast",
  SHOW_PET_MENU: "overlay:show-pet-menu",
  REQUEST_CLOSE: "overlay:request-close",
  DRAWER_OPEN: "drawer:open",
  LLM_CHUNK: "llm:chunk",
  LLM_DONE: "llm:done",
  LLM_ERROR: "llm:error",
} as const;

export const ALLOWED_ACTION_ICONS = [
  "search",
  "languages",
  "sparkles",
  "align-left",
  "save",
  "globe",
  "wand-2",
  "book-open",
  "code-2",
  "bookmark",
  "message-square",
  "file-text",
] as const;

/**
 * @brief Normalize unknown thrown values from Tauri invoke into `AppError`.
 */
export function toAppError(err: unknown): AppError {
  if (
    typeof err === "object" &&
    err !== null &&
    "code" in err &&
    "message" in err &&
    typeof (err as AppError).code === "string" &&
    typeof (err as AppError).message === "string"
  ) {
    const typed = err as AppError;
    return {
      code: typed.code,
      message: typed.message,
      detail: typeof typed.detail === "string" ? typed.detail : null,
    };
  }
  const message = err instanceof Error ? err.message : String(err);
  return { code: "SYSTEM_ERROR", message, detail: null };
}
