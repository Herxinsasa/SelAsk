/**
 * @brief Overlay window state machine: action bar, single bubble, streaming LLM, and archive flow.
 */

import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";
import { tauriIpc, type IpcClient } from "@/services/ipc";
import { findValidAnnotationProfile } from "@/stores/appStore";
import {
  toAppError,
  type ActionItem,
  type AppConfigView,
  type AppError,
  type ChatMessage,
  type CloseReason,
  type LlmChunkEvent,
  type LlmDoneEvent,
  type LlmErrorEvent,
  type SelectionContext,
  type ToastKind,
} from "@/types/contract";

export type OverlayView = "hidden" | "action_bar" | "bubble" | "toast" | "pet_menu";
export type BubbleMode = "ai" | "archive";

const TEXT_PLACEHOLDER = "{{text}}";

export const REPLY_STYLE_INSTRUCTIONS: Record<string, string> = {
  concise: "回答请尽量通俗简洁、直奔重点，避免冗余客套。",
  professional: "请使用严谨准确的术语与结构化表述进行解答，必要时说明边界条件。",
  analogy: "请结合通俗生活类比或简短示例来讲解，帮助快速直观理解。",
  bullets: "请使用精炼的要点列表分条呈现结论与关键细节，方便快速扫读。",
};

function buildEffectiveSystemPrompt(
  basePrompt: string | null,
  config: AppConfigView,
): string | null {
  const styleText =
    config.replyStyle === "custom"
      ? config.customReplyStylePrompt.trim()
      : (REPLY_STYLE_INSTRUCTIONS[config.replyStyle] ?? "");
  const parts = [basePrompt?.trim(), styleText].filter((v): v is string => Boolean(v && v.length > 0));
  return parts.length > 0 ? parts.join("\n\n") : null;
}

export interface OverlayState {
  view: OverlayView;
  bubbleMode: BubbleMode;
  selection: SelectionContext | null;
  pendingSelection: SelectionContext | null;
  activeAction: ActionItem | null;
  actionTitle: string;
  activeProfileId: string | null;
  activeProfileName: string | null;
  systemPrompt: string | null;
  messages: ChatMessage[];
  activeRequestId: string | null;
  isStreaming: boolean;
  error: AppError | null;
  degradedNotice: string | null;
  reflection: string;
  savingArchive: boolean;
  archiveError: AppError | null;
  unsavedGuardOpen: boolean;
  interactive: boolean;
  toastMessage: string;
  toastKind: ToastKind;
  toastSeq: number;
  petMenuSeq: number;
  moreMenuOpen: boolean;
  handleShowActionBar: (selection: SelectionContext) => Promise<void>;
  handleShowToast: (message: string, kind?: ToastKind) => void;
  handleShowPetMenu: () => void;
  handleRequestClose: (reason: CloseReason) => Promise<void>;
  forceClose: () => Promise<void>;
  discardAndContinue: () => Promise<void>;
  dismissUnsavedGuard: () => void;
  setInteractive: (interactive: boolean) => void;
  setReflection: (reflection: string) => void;
  setMoreMenuOpen: (open: boolean) => void;
  runAction: (action: ActionItem, config: AppConfigView) => Promise<void>;
  enterArchiveFromBubble: () => void;
  sendFollowUp: (question: string) => Promise<void>;
  stopStreaming: () => Promise<void>;
  retryLastRequest: () => Promise<void>;
  handleLlmChunk: (event: LlmChunkEvent) => void;
  handleLlmDone: (event: LlmDoneEvent) => void;
  handleLlmError: (event: LlmErrorEvent) => void;
  saveArchive: () => Promise<boolean>;
  copyText: (text: string) => Promise<boolean>;
}

const IDLE_DATA = {
  view: "hidden" as OverlayView,
  bubbleMode: "ai" as BubbleMode,
  selection: null as SelectionContext | null,
  pendingSelection: null as SelectionContext | null,
  activeAction: null as ActionItem | null,
  actionTitle: "",
  activeProfileId: null as string | null,
  activeProfileName: null as string | null,
  systemPrompt: null as string | null,
  messages: [] as ChatMessage[],
  activeRequestId: null as string | null,
  isStreaming: false,
  error: null as AppError | null,
  degradedNotice: null as string | null,
  reflection: "",
  savingArchive: false,
  archiveError: null as AppError | null,
  unsavedGuardOpen: false,
  interactive: false,
  toastMessage: "",
  toastKind: "ok" as ToastKind,
  moreMenuOpen: false,
};

function defaultGenerateId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `req-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function hasUnsavedReflection(state: OverlayState): boolean {
  return (
    state.view === "bubble" &&
    state.bubbleMode === "archive" &&
    state.reflection.trim().length > 0
  );
}

function fillTextTemplate(template: string | null, text: string): string {
  const raw = (template ?? "").trim();
  if (!raw) {
    return text;
  }
  if (raw.includes(TEXT_PLACEHOLDER)) {
    return raw.replace(TEXT_PLACEHOLDER, () => text);
  }
  return `${raw}\n\n${text}`;
}

function extractArchiveParts(messages: ChatMessage[]): {
  aiNote: string;
  followUps: ChatMessage[];
} {
  const firstAssistant = messages.findIndex((msg) => msg.role === "assistant");
  if (firstAssistant < 0) {
    return { aiNote: "", followUps: [] };
  }
  return {
    aiNote: messages[firstAssistant]?.content ?? "",
    followUps: messages.slice(firstAssistant + 1).filter((msg) => msg.content.trim().length > 0),
  };
}

function stripTrailingEmptyAssistant(messages: ChatMessage[]): ChatMessage[] {
  if (messages.length === 0) {
    return [];
  }
  const last = messages[messages.length - 1];
  if (last && last.role === "assistant" && last.content.length === 0) {
    return messages.slice(0, -1);
  }
  return messages.slice();
}

function extractFileName(filePath: string): string {
  const parts = filePath.split(/[\\/]/);
  return parts[parts.length - 1] || "当日笔记.md";
}

function resolveAiProfile(action: ActionItem, config: AppConfigView) {
  if (action.profileId) {
    const explicit = config.apiProfiles.find((item) => item.id === action.profileId);
    if (explicit) {
      return explicit;
    }
  }
  return findValidAnnotationProfile(config.apiProfiles, config.defaultProfileId);
}

/** @brief Create an isolated vanilla Zustand overlay store bound to `ipc`. */
export function createOverlayStore(
  ipc: IpcClient = tauriIpc,
  generateId: () => string = defaultGenerateId,
): StoreApi<OverlayState> {
  return createStore<OverlayState>((set, get) => {
    const startStream = async (params: {
      profileId: string;
      systemPrompt: string | null;
      outgoing: ChatMessage[];
      archiveDegrade: boolean;
    }): Promise<void> => {
      const requestId = generateId();
      set({
        activeRequestId: requestId,
        messages: [...params.outgoing, { role: "assistant", content: "" }],
        isStreaming: true,
        error: null,
        degradedNotice: null,
      });
      try {
        await ipc.llmStartStream({
          requestId,
          profileId: params.profileId,
          systemPrompt: params.systemPrompt,
          messages: params.outgoing,
        });
      } catch (err) {
        if (get().activeRequestId !== requestId) {
          return;
        }
        const appErr = toAppError(err);
        if (params.archiveDegrade) {
          set({
            isStreaming: false,
            error: null,
            degradedNotice: `AI 自动注解生成失败（${appErr.message}），仍可直接保存原文与个人感悟。`,
          });
        } else {
          set({ isStreaming: false, error: appErr });
        }
      }
    };

    const openActionBarFor = async (selection: SelectionContext): Promise<void> => {
      const prev = get();
      if (prev.activeRequestId && prev.isStreaming) {
        void ipc.llmCancelStream(prev.activeRequestId);
      }
      await ipc.overlayUpdateAnchor(selection.anchorX, selection.anchorY);
      set({
        ...IDLE_DATA,
        view: "action_bar",
        selection,
      });
    };

    return {
      ...IDLE_DATA,
      toastSeq: 0,
      petMenuSeq: 0,

      handleShowActionBar: async (selection) => {
        if (hasUnsavedReflection(get())) {
          set({
            pendingSelection: selection,
            unsavedGuardOpen: true,
            interactive: true,
          });
          return;
        }
        await openActionBarFor(selection);
      },

      handleShowToast: (message, kind = "ok") => {
        set((state) => ({
          ...IDLE_DATA,
          view: "toast",
          toastMessage: message,
          toastKind: kind,
          toastSeq: state.toastSeq + 1,
          interactive: false,
        }));
      },

      handleShowPetMenu: () => {
        const prev = get();
        if (hasUnsavedReflection(prev)) {
          set({ unsavedGuardOpen: true, interactive: true });
          return;
        }
        if (prev.activeRequestId && prev.isStreaming) {
          void ipc.llmCancelStream(prev.activeRequestId);
        }
        set((state) => ({
          ...IDLE_DATA,
          view: "pet_menu",
          petMenuSeq: state.petMenuSeq + 1,
          interactive: false,
        }));
      },

      handleRequestClose: async (_reason) => {
        const state = get();
        if (state.view === "hidden" || state.view === "toast") {
          return;
        }
        if (hasUnsavedReflection(state)) {
          set({ unsavedGuardOpen: true, interactive: true });
          return;
        }
        await get().forceClose();
      },

      forceClose: async () => {
        set({ ...IDLE_DATA });
        await ipc.overlayHide();
      },

      discardAndContinue: async () => {
        const pending = get().pendingSelection;
        if (pending) {
          await openActionBarFor(pending);
        } else {
          await get().forceClose();
        }
      },

      dismissUnsavedGuard: () => {
        set({ unsavedGuardOpen: false, pendingSelection: null });
      },

      setInteractive: (interactive) => set({ interactive }),

      setReflection: (reflection) => set({ reflection, archiveError: null }),

      setMoreMenuOpen: (moreMenuOpen) => set({ moreMenuOpen }),

      runAction: async (action, config) => {
        const { selection } = get();
        if (!selection) {
          return;
        }
        set({ moreMenuOpen: false });

        if (action.kind === "search") {
          try {
            await ipc.systemOpenSearch(action.urlTemplate ?? "", selection.text);
            await get().forceClose();
          } catch (err) {
            set({
              view: "bubble",
              bubbleMode: "ai",
              activeAction: action,
              actionTitle: action.name,
              error: toAppError(err),
              interactive: false,
            });
          }
          return;
        }

        if (action.kind === "archive") {
          const profile = findValidAnnotationProfile(
            config.apiProfiles,
            config.archive.annotationProfileId,
          );
          set({
            view: "bubble",
            bubbleMode: "archive",
            activeAction: action,
            actionTitle: action.name,
            activeProfileId: profile?.id ?? null,
            activeProfileName: profile?.name ?? null,
            systemPrompt: null,
            messages: [],
            activeRequestId: null,
            isStreaming: false,
            error: null,
            degradedNotice: null,
            reflection: "",
            archiveError: null,
            unsavedGuardOpen: false,
            interactive: true,
          });
          if (!profile) {
            set({
              degradedNotice: "未检测到可用的 AI 模型配置，已降级为仅保存原文、时间与个人感悟。",
            });
            return;
          }
          const prompt = fillTextTemplate(config.archive.annotationPrompt, selection.text);
          await startStream({
            profileId: profile.id,
            systemPrompt: null,
            outgoing: [{ role: "user", content: prompt }],
            archiveDegrade: true,
          });
          return;
        }

        const profile = resolveAiProfile(action, config);
        if (!profile || profile.keyDecryptFailed) {
          set({
            view: "bubble",
            bubbleMode: "ai",
            activeAction: action,
            actionTitle: action.name,
            activeProfileId: null,
            activeProfileName: null,
            systemPrompt: action.systemPrompt,
            messages: [],
            activeRequestId: null,
            isStreaming: false,
            degradedNotice: null,
            error: {
              code: profile?.keyDecryptFailed ? "KEY_DECRYPT_FAILED" : "PROFILE_NOT_FOUND",
              message: profile?.keyDecryptFailed
                ? "当前绑定的 API 密钥无法在本机解密，请前往设置重新填写。"
                : "尚未配置可用的 AI 模型，请前往「设置 -> API」新增或设为默认。",
              detail: null,
            },
            interactive: false,
          });
          return;
        }

        const effectiveSystemPrompt = buildEffectiveSystemPrompt(action.systemPrompt, config);
        set({
          view: "bubble",
          bubbleMode: "ai",
          activeAction: action,
          actionTitle: action.name,
          activeProfileId: profile.id,
          activeProfileName: profile.name,
          systemPrompt: effectiveSystemPrompt,
          reflection: "",
          archiveError: null,
          unsavedGuardOpen: false,
          interactive: false,
        });
        const userPrompt = fillTextTemplate(action.userPromptTemplate, selection.text);
        await startStream({
          profileId: profile.id,
          systemPrompt: effectiveSystemPrompt,
          outgoing: [{ role: "user", content: userPrompt }],
          archiveDegrade: false,
        });
      },

      enterArchiveFromBubble: () => {
        set({
          bubbleMode: "archive",
          interactive: true,
          archiveError: null,
          unsavedGuardOpen: false,
        });
      },

      sendFollowUp: async (question) => {
        const trimmed = question.trim();
        const state = get();
        if (!trimmed || state.isStreaming || !state.activeProfileId) {
          return;
        }
        const history = stripTrailingEmptyAssistant(state.messages);
        const outgoing: ChatMessage[] = [...history, { role: "user", content: trimmed }];
        await startStream({
          profileId: state.activeProfileId,
          systemPrompt: state.systemPrompt,
          outgoing,
          archiveDegrade: false,
        });
      },

      stopStreaming: async () => {
        const { activeRequestId, isStreaming } = get();
        if (!activeRequestId || !isStreaming) {
          return;
        }
        set({ isStreaming: false });
        await ipc.llmCancelStream(activeRequestId);
      },

      retryLastRequest: async () => {
        const state = get();
        if (state.isStreaming || !state.activeProfileId) {
          return;
        }
        const trimmed = state.messages.slice();
        while (trimmed.length > 0 && trimmed[trimmed.length - 1]?.role === "assistant") {
          trimmed.pop();
        }
        if (trimmed.length === 0) {
          return;
        }
        await startStream({
          profileId: state.activeProfileId,
          systemPrompt: state.systemPrompt,
          outgoing: trimmed,
          archiveDegrade: state.bubbleMode === "archive",
        });
      },

      handleLlmChunk: (event) => {
        const state = get();
        if (event.requestId !== state.activeRequestId) {
          return;
        }
        const next = state.messages.slice();
        const last = next[next.length - 1];
        if (last && last.role === "assistant") {
          next[next.length - 1] = { ...last, content: last.content + event.delta };
        } else {
          next.push({ role: "assistant", content: event.delta });
        }
        set({ messages: next });
      },

      handleLlmDone: (event) => {
        if (event.requestId !== get().activeRequestId) {
          return;
        }
        set({ isStreaming: false });
      },

      handleLlmError: (event) => {
        const state = get();
        if (event.requestId !== state.activeRequestId) {
          return;
        }
        if (event.error.code === "LLM_CANCELLED") {
          set({ isStreaming: false });
          return;
        }
        if (state.bubbleMode === "archive") {
          set({
            isStreaming: false,
            error: null,
            degradedNotice: `AI 自动注解生成失败（${event.error.message}），仍可直接保存原文与个人感悟。`,
          });
          return;
        }
        set({ isStreaming: false, error: event.error });
      },

      saveArchive: async () => {
        const state = get();
        if (!state.selection || state.savingArchive) {
          return false;
        }
        const { aiNote, followUps } = extractArchiveParts(state.messages);
        set({ savingArchive: true, archiveError: null });
        try {
          const entry = await ipc.archiveSave({
            selection: state.selection,
            actionName: state.actionTitle || "归档",
            aiNote,
            followUps,
            reflection: state.reflection,
          });
          const fileName = extractFileName(entry.filePath);
          set({ ...IDLE_DATA });
          // Contract: strictly call overlayHide BEFORE overlayShowToast.
          await ipc.overlayHide();
          await ipc.overlayShowToast(`已归档至 ${fileName}`);
          return true;
        } catch (err) {
          set({ savingArchive: false, archiveError: toAppError(err) });
          return false;
        }
      },

      copyText: async (text) => {
        try {
          await ipc.systemCopyText(text);
          return true;
        } catch {
          return false;
        }
      },
    };
  });
}

/** @brief Default singleton overlay store wired to Tauri runtime IPC. */
export const overlayStore = createOverlayStore(tauriIpc);

/** @brief React hook reading the singleton overlay store. */
export function useOverlayStore<T>(selector: (state: OverlayState) => T): T {
  return useStore(overlayStore, selector);
}
