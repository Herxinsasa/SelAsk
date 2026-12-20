import { describe, expect, it, vi } from "vitest";
import type { IpcClient } from "@/services/ipc";
import type {
  ActionItem,
  ApiProfileView,
  AppConfigView,
  HistoryEntry,
  SelectionContext,
} from "@/types/contract";
import { createOverlayStore } from "@/stores/overlayStore";

function makeProfile(overrides: Partial<ApiProfileView> = {}): ApiProfileView {
  return {
    id: "prof-1",
    name: "DeepSeek-V3",
    protocol: "openai_compat",
    baseUrl: "https://api.example.com/v1",
    model: "deepseek-chat",
    hasApiKey: true,
    keyMask: "sk-****1234",
    keyDecryptFailed: false,
    temperature: 0.3,
    maxTokens: null,
    topP: null,
    timeoutSec: 60,
    extraParamsJson: null,
    thinkingDepth: "off",
    ...overrides,
  };
}

function makeAction(overrides: Partial<ActionItem> = {}): ActionItem {
  return {
    id: "explain",
    name: "解释",
    icon: "sparkles",
    kind: "ai",
    builtin: true,
    enabled: true,
    order: 2,
    profileId: "prof-1",
    systemPrompt: "你是简洁的技术导师。",
    userPromptTemplate: "请解释：{{text}}",
    urlTemplate: null,
    ...overrides,
  };
}

function makeConfig(overrides: Partial<AppConfigView> = {}): AppConfigView {
  return {
    version: 1,
    isPortable: true,
    appDir: "C:\\SelAsk",
    dataDir: "C:\\SelAsk\\data",
    theme: "light",
    activePetId: "octo",
    defaultProfileId: "prof-1",
    petPosition: null,
    selectionPaused: false,
    autostartEnabled: false,
    blacklist: [],
    apiProfiles: [makeProfile()],
    actions: [
      makeAction(),
      makeAction({
        id: "archive",
        name: "归档",
        icon: "save",
        kind: "archive",
        order: 4,
        profileId: null,
        systemPrompt: null,
        userPromptTemplate: null,
      }),
    ],
    archive: {
      rootDir: "C:\\SelAsk\\notes",
      filenameTemplate: "{{date}}.md",
      contentTemplate: "> {{quote}}\n\n{{ai_note}}\n{{reflection}}",
      annotationProfileId: null,
      annotationPrompt: "请生成简短中文注解与标签：{{text}}",
    },
    replyStyle: "concise",
    customReplyStylePrompt: "",
    ...overrides,
  };
}

function makeSelection(overrides: Partial<SelectionContext> = {}): SelectionContext {
  return {
    selectionId: "sel-1",
    text: "idempotency ensures safe retries",
    sourceApp: "chrome.exe",
    windowTitle: "DDIA - Chrome",
    sourceUrl: null,
    anchorX: 300,
    anchorY: 420,
    capturedAt: "2026-12-18T08:30:00+08:00",
    ...overrides,
  };
}

function makeMockIpc() {
  const callOrder: string[] = [];
  const ipc: IpcClient = {
    appGetBootstrap: vi.fn(),
    configUpdateGeneral: vi.fn(),
    configSaveApiProfile: vi.fn(),
    configDeleteApiProfile: vi.fn(),
    configSaveActions: vi.fn(),
    configResetDefaults: vi.fn(),
    systemSetAutostart: vi.fn(),
    systemOpenSearch: vi.fn().mockResolvedValue(undefined),
    systemCopyText: vi.fn().mockResolvedValue(undefined),
    systemQuit: vi.fn().mockResolvedValue(undefined),
    systemListRunningApps: vi.fn().mockResolvedValue([]),
    systemOpenPath: vi.fn().mockResolvedValue(undefined),
    systemChangeDataDir: vi.fn().mockResolvedValue("E:\\SelAskData"),
    systemRestart: vi.fn().mockResolvedValue(undefined),
    llmStartStream: vi.fn().mockResolvedValue(undefined),
    llmCancelStream: vi.fn().mockResolvedValue(undefined),
    llmTestConnection: vi.fn(),
    llmFetchModels: vi.fn().mockResolvedValue([]),
    archiveImportTemplate: vi.fn(),
    archiveSave: vi.fn().mockResolvedValue({
      id: "hist-1",
      savedAt: "2026-12-18T08:31:00+08:00",
      filePath: "C:\\SelAsk\\notes\\2026-12-18.md",
      actionName: "归档",
      sourceTitle: "DDIA - Chrome",
      quotePreview: "idempotency ensures safe retries",
      renderedMarkdown: "> idempotency",
    } satisfies HistoryEntry),
    historyList: vi.fn(),
    historyOpenFile: vi.fn(),
    historyRevealDir: vi.fn(),
    petImportPack: vi.fn(),
    petExportTemplate: vi.fn(),
    petDeleteCustom: vi.fn(),
    petSavePosition: vi.fn(),
    petClearError: vi.fn(),
    petShowContextMenu: vi.fn(),
    petExecMenuAction: vi.fn().mockResolvedValue(undefined),
    overlaySetMode: vi.fn().mockResolvedValue(undefined),
    overlayUpdateAnchor: vi.fn().mockImplementation(async () => {
      callOrder.push("overlayUpdateAnchor");
    }),
    overlayHide: vi.fn().mockImplementation(async () => {
      callOrder.push("overlayHide");
    }),
    overlayShowToast: vi.fn().mockImplementation(async () => {
      callOrder.push("overlayShowToast");
    }),
    drawerOpen: vi.fn().mockResolvedValue(undefined),
    drawerHide: vi.fn().mockResolvedValue(undefined),
    drawerSetDialogOpen: vi.fn().mockResolvedValue(undefined),
  };
  return { ipc, callOrder };
}

function makeSeqId() {
  let n = 0;
  return () => `req-${++n}`;
}

describe("overlayStore TDD suite (TC-043 ~ TC-048)", () => {
  it("TC-043: drops stale llm:chunk and llm:error events for superseded requestId", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const config = makeConfig();
    await store.getState().handleShowActionBar(makeSelection());

    await store.getState().runAction(makeAction({ id: "explain", name: "解释" }), config);
    await store.getState().runAction(makeAction({ id: "translate", name: "翻译" }), config);
    expect(store.getState().activeRequestId).toBe("req-2");

    store.getState().handleLlmChunk({ requestId: "req-1", delta: "stale text" });
    store.getState().handleLlmError({
      requestId: "req-1",
      error: { code: "LLM_UPSTREAM", message: "old fail", detail: null },
    });
    expect(store.getState().error).toBeNull();
    expect(store.getState().isStreaming).toBe(true);
    expect(store.getState().messages[1]?.content).toBe("");

    store.getState().handleLlmChunk({ requestId: "req-2", delta: "幂等性" });
    store.getState().handleLlmDone({ requestId: "req-2", finishReason: "stop" });
    expect(store.getState().messages[1]?.content).toBe("幂等性");
    expect(store.getState().isStreaming).toBe(false);
  });

  it("TC-044: sends full conversation history on follow-up and ignores LLM_CANCELLED silently", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(makeAction(), makeConfig());
    store.getState().handleLlmChunk({ requestId: "req-1", delta: "首次回答" });
    store.getState().handleLlmDone({ requestId: "req-1", finishReason: "stop" });

    await store.getState().sendFollowUp("HTTP 哪些方法幂等？");
    expect(ipc.llmStartStream).toHaveBeenLastCalledWith({
      requestId: "req-2",
      profileId: "prof-1",
      systemPrompt: expect.stringContaining("你是简洁的技术导师。"),
      messages: [
        { role: "user", content: "请解释：idempotency ensures safe retries" },
        { role: "assistant", content: "首次回答" },
        { role: "user", content: "HTTP 哪些方法幂等？" },
      ],
    });

    store.getState().handleLlmChunk({ requestId: "req-2", delta: "GET 和 PUT" });
    await store.getState().stopStreaming();
    store.getState().handleLlmError({
      requestId: "req-2",
      error: { code: "LLM_CANCELLED", message: "cancelled", detail: null },
    });
    expect(store.getState().error).toBeNull();
    expect(store.getState().isStreaming).toBe(false);
    expect(store.getState().messages[3]?.content).toBe("GET 和 PUT");
  });

  it("TC-045: guards unsaved reflection on request-close and hides immediately when empty", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const config = makeConfig({ apiProfiles: [] });
    const archiveAction = config.actions[1]!;

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(archiveAction, config);
    await store.getState().handleRequestClose("escape");
    expect(ipc.overlayHide).toHaveBeenCalledTimes(1);
    expect(store.getState().view).toBe("hidden");

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(archiveAction, config);
    store.getState().setReflection("接口防重提交灵感");
    await store.getState().handleRequestClose("outside_click");
    expect(ipc.overlayHide).toHaveBeenCalledTimes(1);
    expect(store.getState().unsavedGuardOpen).toBe(true);
    expect(store.getState().interactive).toBe(true);
  });

  it("TC-046: stashes new external selection without updating anchor when reflection is unsaved", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const config = makeConfig({ apiProfiles: [] });

    await store.getState().handleShowActionBar(makeSelection({ selectionId: "sel-1", anchorX: 100, anchorY: 200 }));
    await store.getState().runAction(config.actions[1]!, config);
    store.getState().setReflection("尚未保存的思考");

    const nextSel = makeSelection({ selectionId: "sel-2", anchorX: 900, anchorY: 800, text: "new text" });
    await store.getState().handleShowActionBar(nextSel);

    expect(ipc.overlayUpdateAnchor).toHaveBeenCalledTimes(1);
    expect(ipc.overlayUpdateAnchor).toHaveBeenCalledWith(100, 200);
    expect(store.getState().selection?.selectionId).toBe("sel-1");
    expect(store.getState().pendingSelection?.selectionId).toBe("sel-2");
    expect(store.getState().unsavedGuardOpen).toBe(true);
    expect(store.getState().interactive).toBe(true);
  });

  it("TC-047: falls back to first valid profile on direct archive and degrades cleanly when absent or failing", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const broken = makeProfile({ id: "broken", keyDecryptFailed: true });
    const healthy = makeProfile({ id: "healthy", name: "Healthy" });
    const config = makeConfig({ apiProfiles: [broken, healthy] });

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(config.actions[1]!, config);
    expect(ipc.llmStartStream).toHaveBeenCalledWith(
      expect.objectContaining({ profileId: "healthy", requestId: "req-1" }),
    );
    expect(store.getState().degradedNotice).toBeNull();

    store.getState().handleLlmError({
      requestId: "req-1",
      error: { code: "LLM_NETWORK", message: "网络异常", detail: null },
    });
    expect(store.getState().degradedNotice).toContain("网络异常");
    expect(store.getState().error).toBeNull();
    expect(store.getState().savingArchive).toBe(false);

    const noKeyConfig = makeConfig({ apiProfiles: [broken] });
    const store2 = createOverlayStore(ipc, makeSeqId());
    await store2.getState().handleShowActionBar(makeSelection());
    await store2.getState().runAction(noKeyConfig.actions[1]!, noKeyConfig);
    expect(store2.getState().degradedNotice).not.toBeNull();
    expect(store2.getState().isStreaming).toBe(false);
  });

  it("TC-048: preserves reflection on archive_save error and calls overlayHide strictly before overlayShowToast on success", async () => {
    const { ipc, callOrder } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const config = makeConfig({ apiProfiles: [] });

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(config.actions[1]!, config);
    store.getState().setReflection("关键笔记不能丢");

    vi.mocked(ipc.archiveSave).mockRejectedValueOnce({
      code: "ARCHIVE_IO_ERROR",
      message: "磁盘无写入权限",
      detail: null,
    });
    const failed = await store.getState().saveArchive();
    expect(failed).toBe(false);
    expect(store.getState().reflection).toBe("关键笔记不能丢");
    expect(store.getState().view).toBe("bubble");
    expect(store.getState().archiveError?.code).toBe("ARCHIVE_IO_ERROR");
    expect(ipc.overlayHide).not.toHaveBeenCalled();

    callOrder.length = 0;
    const ok = await store.getState().saveArchive();
    expect(ok).toBe(true);
    expect(store.getState().view).toBe("hidden");
    expect(store.getState().reflection).toBe("");
    expect(callOrder).toEqual(["overlayHide", "overlayShowToast"]);
    expect(ipc.overlayShowToast).toHaveBeenCalledWith("已归档至 2026-12-18.md");
  });

  it("regression: retryLastRequest strips partial failed assistant message before resending", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(makeAction(), makeConfig());
    store.getState().handleLlmChunk({ requestId: "req-1", delta: "截断内容" });
    store.getState().handleLlmError({
      requestId: "req-1",
      error: { code: "LLM_NETWORK", message: "连接断开", detail: null },
    });

    await store.getState().retryLastRequest();
    expect(ipc.llmStartStream).toHaveBeenLastCalledWith({
      requestId: "req-2",
      profileId: "prof-1",
      systemPrompt: expect.stringContaining("你是简洁的技术导师。"),
      messages: [{ role: "user", content: "请解释：idempotency ensures safe retries" }],
    });
  });

  it("appends configured replyStyle instruction into AI systemPrompt", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const config = makeConfig({
      replyStyle: "custom",
      customReplyStylePrompt: "用海盗语气总结",
    });
    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(makeAction(), config);

    expect(ipc.llmStartStream).toHaveBeenCalledWith(
      expect.objectContaining({
        systemPrompt: "你是简洁的技术导师。\n\n用海盗语气总结",
      }),
    );
  });

  it("falls back unbound AI action to config.defaultProfileId and first healthy profile", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());
    const p1 = makeProfile({ id: "p1", name: "Primary" });
    const p2 = makeProfile({ id: "p2", name: "Backup" });
    const config = makeConfig({
      apiProfiles: [p1, p2],
      defaultProfileId: "p2",
    });
    const unboundAction = makeAction({ profileId: null });

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(unboundAction, config);

    expect(ipc.llmStartStream).toHaveBeenCalledWith(
      expect.objectContaining({ profileId: "p2" }),
    );
  });

  it("increments toastSeq on consecutive identical toasts while already in toast view", () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());

    store.getState().handleShowToast("已归档到今日笔记");
    const firstSeq = store.getState().toastSeq;
    expect(store.getState().view).toBe("toast");
    expect(firstSeq).toBe(1);

    store.getState().handleShowToast("已归档到今日笔记");
    expect(store.getState().view).toBe("toast");
    expect(store.getState().toastMessage).toBe("已归档到今日笔记");
    expect(store.getState().toastSeq).toBe(firstSeq + 1);
  });

  it("opens pet_menu, increments petMenuSeq, cancels active stream, respects unsaved guard, and closes cleanly", async () => {
    const { ipc } = makeMockIpc();
    const store = createOverlayStore(ipc, makeSeqId());

    store.getState().handleShowPetMenu();
    expect(store.getState().view).toBe("pet_menu");
    expect(store.getState().petMenuSeq).toBe(1);

    store.getState().handleShowPetMenu();
    expect(store.getState().petMenuSeq).toBe(2);

    await store.getState().handleRequestClose("outside_click");
    expect(store.getState().view).toBe("hidden");
    expect(ipc.overlayHide).toHaveBeenCalledTimes(1);

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(makeAction(), makeConfig());
    expect(store.getState().isStreaming).toBe(true);
    store.getState().handleShowPetMenu();
    expect(ipc.llmCancelStream).toHaveBeenCalledWith("req-1");
    expect(store.getState().view).toBe("pet_menu");
    expect(store.getState().isStreaming).toBe(false);

    await store.getState().handleShowActionBar(makeSelection());
    await store.getState().runAction(makeAction({ id: "archive", kind: "archive" }), makeConfig());
    store.getState().setReflection("未保存感悟");
    store.getState().handleShowPetMenu();
    expect(store.getState().view).toBe("bubble");
    expect(store.getState().unsavedGuardOpen).toBe(true);
  });
});
