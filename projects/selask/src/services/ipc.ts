/**
 * @brief Strongly typed wrapper around Tauri v2 IPC `invoke` commands.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ActionItem,
  ApiProfileUpsertInput,
  AppConfigView,
  BootstrapPayload,
  ChatMessage,
  DrawerTab,
  GeneralConfigPatch,
  HistoryEntry,
  OverlayMode,
  PetMenuActionId,
  PetSummary,
  ResetScope,
  RunningAppItem,
  SelectionContext,
  SettingsSubTab,
  ToastKind,
} from "@/types/contract";

export interface IpcClient {
  appGetBootstrap: () => Promise<BootstrapPayload>;
  configUpdateGeneral: (patch: GeneralConfigPatch) => Promise<AppConfigView>;
  configSaveApiProfile: (input: ApiProfileUpsertInput) => Promise<AppConfigView>;
  configDeleteApiProfile: (profileId: string) => Promise<AppConfigView>;
  configSaveActions: (actions: ActionItem[]) => Promise<AppConfigView>;
  configResetDefaults: (scope: ResetScope) => Promise<AppConfigView>;
  systemSetAutostart: (enabled: boolean) => Promise<AppConfigView>;
  systemOpenSearch: (urlTemplate: string, query: string) => Promise<void>;
  systemCopyText: (text: string) => Promise<void>;
  systemQuit: () => Promise<void>;
  systemListRunningApps: () => Promise<RunningAppItem[]>;
  systemOpenPath: (path: string) => Promise<void>;
  systemChangeDataDir: (targetDir: string) => Promise<string>;
  systemRestart: () => Promise<void>;
  llmStartStream: (params: {
    requestId: string;
    profileId: string;
    systemPrompt: string | null;
    messages: ChatMessage[];
  }) => Promise<void>;
  llmCancelStream: (requestId: string) => Promise<void>;
  llmTestConnection: (params: {
    profileId: string | null;
    draft: ApiProfileUpsertInput | null;
  }) => Promise<{ ok: true; latencyMs: number }>;
  llmFetchModels: (params: {
    profileId: string | null;
    draft: ApiProfileUpsertInput | null;
  }) => Promise<string[]>;
  archiveImportTemplate: (sourcePath: string) => Promise<{ content: string; fileName: string }>;
  archiveSave: (params: {
    selection: SelectionContext;
    actionName: string;
    aiNote: string;
    followUps: ChatMessage[];
    reflection: string;
  }) => Promise<HistoryEntry>;
  historyList: (limit?: number) => Promise<HistoryEntry[]>;
  historyOpenFile: (entryId: string) => Promise<void>;
  historyRevealDir: (entryId: string) => Promise<void>;
  petImportPack: (sourcePath: string) => Promise<{ pet: PetSummary; pets: PetSummary[] }>;
  petExportTemplate: (targetDir: string) => Promise<string>;
  petDeleteCustom: (petId: string) => Promise<{ pets: PetSummary[]; config: AppConfigView }>;
  petSavePosition: (x: number, y: number) => Promise<void>;
  petClearError: () => Promise<void>;
  petShowContextMenu: () => Promise<void>;
  petExecMenuAction: (actionId: PetMenuActionId) => Promise<void>;
  overlaySetMode: (params: {
    mode: OverlayMode;
    logicalWidth: number;
    logicalHeight: number;
  }) => Promise<void>;
  overlayUpdateAnchor: (x: number, y: number) => Promise<void>;
  overlayHide: () => Promise<void>;
  overlayShowToast: (message: string, durationMs?: number, kind?: ToastKind) => Promise<void>;
  drawerOpen: (tab: DrawerTab, subTab?: SettingsSubTab | null) => Promise<void>;
  drawerHide: () => Promise<void>;
  drawerSetDialogOpen: (open: boolean) => Promise<void>;
}

/** @brief Default Tauri runtime IPC implementation. */
export const tauriIpc: IpcClient = {
  appGetBootstrap: () => invoke("app_get_bootstrap"),
  configUpdateGeneral: (patch) => invoke("config_update_general", { patch }),
  configSaveApiProfile: (input) => invoke("config_save_api_profile", { input }),
  configDeleteApiProfile: (profileId) => invoke("config_delete_api_profile", { profileId }),
  configSaveActions: (actions) => invoke("config_save_actions", { actions }),
  configResetDefaults: (scope) => invoke("config_reset_defaults", { scope }),
  systemSetAutostart: (enabled) => invoke("system_set_autostart", { enabled }),
  systemOpenSearch: (urlTemplate, query) => invoke("system_open_search", { urlTemplate, query }),
  systemCopyText: (text) => invoke("system_copy_text", { text }),
  systemQuit: () => invoke("system_quit"),
  systemListRunningApps: () => invoke("system_list_running_apps"),
  systemOpenPath: (path) => invoke("system_open_path", { path }),
  systemChangeDataDir: (targetDir) => invoke("system_change_data_dir", { targetDir }),
  systemRestart: () => invoke("system_restart"),
  llmStartStream: (params) => invoke("llm_start_stream", params),
  llmCancelStream: (requestId) => invoke("llm_cancel_stream", { requestId }),
  llmTestConnection: (params) => invoke("llm_test_connection", params),
  llmFetchModels: (params) => invoke("llm_fetch_models", params),
  archiveImportTemplate: (sourcePath) => invoke("archive_import_template", { sourcePath }),
  archiveSave: (params) => invoke("archive_save", params),
  historyList: (limit) => invoke("history_list", limit === undefined ? {} : { limit }),
  historyOpenFile: (entryId) => invoke("history_open_file", { entryId }),
  historyRevealDir: (entryId) => invoke("history_reveal_dir", { entryId }),
  petImportPack: (sourcePath) => invoke("pet_import_pack", { sourcePath }),
  petExportTemplate: (targetDir) => invoke("pet_export_template", { targetDir }),
  petDeleteCustom: (petId) => invoke("pet_delete_custom", { petId }),
  petSavePosition: (x, y) => invoke("pet_save_position", { x, y }),
  petClearError: () => invoke("pet_clear_error"),
  petShowContextMenu: () => invoke("pet_show_context_menu"),
  petExecMenuAction: (actionId) => invoke("pet_exec_menu_action", { actionId }),
  overlaySetMode: (params) => invoke("overlay_set_mode", params),
  overlayUpdateAnchor: (x, y) => invoke("overlay_update_anchor", { x, y }),
  overlayHide: () => invoke("overlay_hide"),
  overlayShowToast: (message, durationMs, kind) =>
    invoke("overlay_show_toast", {
      message,
      ...(durationMs === undefined ? {} : { durationMs }),
      ...(kind === undefined ? {} : { kind }),
    }),
  drawerOpen: (tab, subTab = null) => invoke("drawer_open", { tab, subTab }),
  drawerHide: () => invoke("drawer_hide"),
  drawerSetDialogOpen: (open) => invoke("drawer_set_dialog_open", { open }),
};
