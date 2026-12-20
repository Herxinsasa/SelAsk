/**
 * @brief Multi-window React entrypoint: registers Tauri listeners strictly before bootstrap.
 */

import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { overlayStore } from "@/stores/overlayStore";
import {
  EVENT_NAMES,
  type ConfigUpdatedEvent,
  type DrawerOpenEvent,
  type HistoryUpdatedEvent,
  type LlmChunkEvent,
  type LlmDoneEvent,
  type LlmErrorEvent,
  type PetStatusEvent,
  type RequestCloseEvent,
  type ShowActionBarEvent,
  type ShowToastEvent,
} from "@/types/contract";
import { subscribeSystemTheme } from "@/utils/theme";
import { DrawerApp } from "@/windows/drawer/DrawerApp";
import { OverlayApp } from "@/windows/overlay/OverlayApp";
import { PetApp } from "@/windows/pet/PetApp";
import "@/styles/tokens.css";

type WindowLabel = "pet" | "overlay" | "drawer";
const BOOTSTRAP_RETRY_DELAYS_MS = [80, 160, 240, 400, 600] as const;

function resolveWindowLabel(): WindowLabel {
  try {
    const label = getCurrentWebviewWindow().label;
    if (label === "overlay" || label === "drawer" || label === "pet") {
      return label;
    }
  } catch {
    // Fallback for plain browser preview outside Tauri runtime.
  }
  return "pet";
}

function RootRouter({ label }: { label: WindowLabel }) {
  const [drawerSignal, setDrawerSignal] = useState<{
    tab: DrawerOpenEvent["tab"];
    subTab: DrawerOpenEvent["subTab"];
    seq: number;
  } | null>(null);

  useEffect(() => {
    let active = true;
    const unlisteners: UnlistenFn[] = [];
    const stopThemeSub = subscribeSystemTheme(() => useAppStore.getState().config?.theme);

    const registerAndBootstrap = async (): Promise<void> => {
      const addGlobal = async <T,>(
        name: string,
        handler: (payload: T) => void,
      ): Promise<void> => {
        const unlisten = await listen<T>(name, (event) => handler(event.payload));
        if (!active) {
          unlisten();
        } else {
          unlisteners.push(unlisten);
        }
      };
      const currentWin = getCurrentWebviewWindow();
      const addTargeted = async <T,>(
        name: string,
        handler: (payload: T) => void,
      ): Promise<void> => {
        const unlisten = await currentWin.listen<T>(name, (event) => handler(event.payload));
        if (!active) {
          unlisten();
        } else {
          unlisteners.push(unlisten);
        }
      };

      // Contract: register ALL event listeners BEFORE calling app_get_bootstrap.
      await addGlobal<ConfigUpdatedEvent>(EVENT_NAMES.CONFIG_UPDATED, (payload) => {
        useAppStore.getState().applyConfigUpdated(payload);
      });
      await addGlobal<PetStatusEvent>(EVENT_NAMES.PET_STATUS, (payload) => {
        useAppStore.getState().setPetState(payload.state);
      });

      if (label === "drawer") {
        await addTargeted<HistoryUpdatedEvent>(EVENT_NAMES.HISTORY_UPDATED, (payload) => {
          useAppStore.getState().prependHistory(payload.entry);
        });
        let seq = 0;
        await addTargeted<DrawerOpenEvent>(EVENT_NAMES.DRAWER_OPEN, (payload) => {
          seq += 1;
          setDrawerSignal({
            tab: payload.tab,
            subTab: payload.subTab,
            seq,
          });
        });
      }

      if (label === "overlay") {
        await addTargeted<ShowActionBarEvent>(EVENT_NAMES.SHOW_ACTION_BAR, (payload) => {
          void (async () => {
            if (!useAppStore.getState().config) {
              try {
                const boot = await tauriIpc.appGetBootstrap();
                useAppStore.getState().setBootstrap(boot);
              } catch {
                // Keep going if bootstrap fails transiently; action bar stays safe.
              }
            }
            await overlayStore.getState().handleShowActionBar(payload.selection);
          })();
        });
        await addTargeted<ShowToastEvent>(EVENT_NAMES.SHOW_TOAST, (payload) => {
          overlayStore.getState().handleShowToast(payload.message, payload.kind ?? "ok");
        });
        await addTargeted<void>(EVENT_NAMES.SHOW_PET_MENU, () => {
          void (async () => {
            if (!useAppStore.getState().config) {
              try {
                const boot = await tauriIpc.appGetBootstrap();
                useAppStore.getState().setBootstrap(boot);
              } catch {
                // Keep going if bootstrap fails transiently; pet menu stays safe.
              }
            }
            overlayStore.getState().handleShowPetMenu();
          })();
        });
        await addTargeted<RequestCloseEvent>(EVENT_NAMES.REQUEST_CLOSE, (payload) => {
          void overlayStore.getState().handleRequestClose(payload.reason);
        });
        await addTargeted<LlmChunkEvent>(EVENT_NAMES.LLM_CHUNK, (payload) => {
          overlayStore.getState().handleLlmChunk(payload);
        });
        await addTargeted<LlmDoneEvent>(EVENT_NAMES.LLM_DONE, (payload) => {
          overlayStore.getState().handleLlmDone(payload);
        });
        await addTargeted<LlmErrorEvent>(EVENT_NAMES.LLM_ERROR, (payload) => {
          overlayStore.getState().handleLlmError(payload);
        });
      }

      for (let attempt = 0; attempt <= BOOTSTRAP_RETRY_DELAYS_MS.length; attempt += 1) {
        if (!active || useAppStore.getState().ready) {
          return;
        }
        try {
          const bootstrap = await tauriIpc.appGetBootstrap();
          if (active) {
            useAppStore.getState().setBootstrap(bootstrap);
          }
          return;
        } catch {
          const delay = BOOTSTRAP_RETRY_DELAYS_MS[attempt];
          if (delay === undefined || !active) {
            return;
          }
          await new Promise<void>((resolve) => {
            window.setTimeout(resolve, delay);
          });
        }
      }
    };

    void registerAndBootstrap().catch(() => {
      // Ignore startup failure outside Tauri host.
    });

    return () => {
      active = false;
      stopThemeSub();
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [label]);

  if (label === "overlay") {
    return <OverlayApp />;
  }
  if (label === "drawer") {
    return <DrawerApp openSignal={drawerSignal} />;
  }
  return <PetApp />;
}

const mount = document.getElementById("root");
if (mount) {
  createRoot(mount).render(
    <StrictMode>
      <RootRouter label={resolveWindowLabel()} />
    </StrictMode>,
  );
}
