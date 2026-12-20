/**
 * @brief Floating selection action bar (1:1 aligned with approved UI prototype).
 */

import { useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Ban, ChevronDown, Copy, EyeOff, GripVertical, Pause, X } from "lucide-react";
import { ActionIcon } from "@/components/ActionIcon";
import { PixelPet } from "@/components/PixelPet";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { useOverlayStore } from "@/stores/overlayStore";
import type { ActionItem } from "@/types/contract";

const MAX_INLINE_ACTIONS = 6;
const MINI_PET_SIZE = 16;

/** @brief Single-row rounded action toolbar with drag handle, mini pet, overflow dropdown, and copy. */
export function ActionBar() {
  const config = useAppStore((s) => s.config);
  const pets = useAppStore((s) => s.pets);
  const selection = useOverlayStore((s) => s.selection);
  const moreMenuOpen = useOverlayStore((s) => s.moreMenuOpen);
  const setMoreMenuOpen = useOverlayStore((s) => s.setMoreMenuOpen);
  const runAction = useOverlayStore((s) => s.runAction);
  const copyText = useOverlayStore((s) => s.copyText);
  const forceClose = useOverlayStore((s) => s.forceClose);
  const [closeMenuOpen, setCloseMenuOpen] = useState(false);
  const submittingRef = useRef(false);

  useEffect(() => {
    setCloseMenuOpen(false);
    submittingRef.current = false;
  }, [selection?.selectionId]);

  const normalizedSourceApp = selection?.sourceApp?.trim().toLowerCase() ?? "";
  const canBlacklistSource =
    normalizedSourceApp.length > 0 &&
    !(config?.blacklist ?? []).some((item) => item.trim().toLowerCase() === normalizedSourceApp);

  const { visibleActions, overflowActions } = useMemo(() => {
    const enabled = (config?.actions ?? [])
      .filter((item) => item.enabled)
      .slice()
      .sort((a, b) => a.order - b.order);
    return {
      visibleActions: enabled.slice(0, MAX_INLINE_ACTIONS),
      overflowActions: enabled.slice(MAX_INLINE_ACTIONS),
    };
  }, [config?.actions]);

  const handleDragStart = async (): Promise<void> => {
    try {
      const win = getCurrentWindow();
      await win.startDragging();
      const pos = await win.outerPosition();
      await tauriIpc.overlayUpdateAnchor(pos.x, pos.y);
    } catch {
      // Ignore canceled native drag.
    }
  };

  const handleActionClick = (action: ActionItem): void => {
    if (!config) {
      return;
    }
    void runAction(action, config);
  };

  const safeShowToast = async (
    message: string,
    durationMs: number | undefined,
    kind: "ok" | "err" | "warn" | "info",
  ): Promise<void> => {
    try {
      await tauriIpc.overlayShowToast(message, durationMs, kind);
    } catch {
      // Ignore transient toast IPC failure after dismissal.
    }
  };

  const handleCopyClick = async (): Promise<void> => {
    if (!selection || submittingRef.current) {
      return;
    }
    submittingRef.current = true;
    try {
      const ok = await copyText(selection.text);
      try {
        await forceClose();
      } catch {
        // Ignore hide failure.
      }
      if (ok) {
        await safeShowToast("已复制选中原文", undefined, "ok");
      }
    } finally {
      submittingRef.current = false;
    }
  };

  const handleDisableInSourceApp = async (): Promise<void> => {
    if (submittingRef.current) {
      return;
    }
    submittingRef.current = true;
    try {
      const latestConfig = useAppStore.getState().config;
      if (!latestConfig || !canBlacklistSource) {
        try {
          await forceClose();
        } catch {
          // Ignore hide failure.
        }
        return;
      }
      const deduped = Array.from(
        new Set([
          ...latestConfig.blacklist.map((item) => item.trim().toLowerCase()).filter(Boolean),
          normalizedSourceApp,
        ]),
      );
      setCloseMenuOpen(false);
      try {
        await forceClose();
      } catch {
        // Closing failure must not block persisting the blacklist update.
      }
      try {
        await tauriIpc.configUpdateGeneral({ blacklist: deduped });
        await safeShowToast(
          `已屏蔽 ${selection?.sourceApp ?? normalizedSourceApp}，可在黑名单恢复`,
          2600,
          "info",
        );
      } catch {
        await safeShowToast("添加黑名单失败", 2400, "err");
      }
    } finally {
      submittingRef.current = false;
    }
  };

  const handlePauseGlobal = async (): Promise<void> => {
    if (submittingRef.current) {
      return;
    }
    submittingRef.current = true;
    try {
      setCloseMenuOpen(false);
      try {
        await forceClose();
      } catch {
        // Closing failure must not block pausing global selection.
      }
      try {
        await tauriIpc.configUpdateGeneral({ selectionPaused: true });
        await safeShowToast("已暂停全局划词", 2200, "warn");
      } catch {
        await safeShowToast("暂停划词失败", 2400, "err");
      }
    } finally {
      submittingRef.current = false;
    }
  };

  return (
    <div className="action-bar-shell">
      <div className="action-bar-wrap" role="toolbar" aria-label="划词操作条">
        <button
          type="button"
          className="drag-handle"
          title="拖拽调整位置"
          aria-label="拖拽调整位置"
          onMouseDown={(e) => {
            if (e.button === 0) {
              void handleDragStart();
            }
          }}
        >
          <GripVertical size={13.5} strokeWidth={2} />
        </button>

        <span className="mini-pet-badge" aria-hidden="true">
          <PixelPet
            petId={config?.activePetId ?? "octo"}
            pets={pets}
            state="idle"
            size={MINI_PET_SIZE}
          />
        </span>

        <span className="divider-v" />

        {visibleActions.map((action) => (
          <button
            key={action.id}
            type="button"
            className="act-btn"
            onClick={() => handleActionClick(action)}
          >
            <ActionIcon name={action.icon} size={14.5} />
            <span>{action.name}</span>
          </button>
        ))}

        {overflowActions.length > 0 && (
          <button
            type="button"
            className={`act-btn ${moreMenuOpen ? "is-open" : ""}`.trim()}
            aria-expanded={moreMenuOpen}
            onClick={() => {
              setCloseMenuOpen(false);
              setMoreMenuOpen(!moreMenuOpen);
            }}
          >
            <span>更多({overflowActions.length})</span>
            <ChevronDown size={13.5} strokeWidth={1.9} />
          </button>
        )}

        <button type="button" className="act-btn" onClick={() => void handleCopyClick()}>
          <Copy size={13.5} strokeWidth={1.8} />
          <span>复制</span>
        </button>

        <span className="divider-v" />

        <button
          type="button"
          className={`act-btn act-btn-icon ${closeMenuOpen ? "is-open" : ""}`.trim()}
          title="隐藏或在此应用禁用"
          aria-label="隐藏或禁用选项"
          aria-expanded={closeMenuOpen}
          onClick={() => {
            setMoreMenuOpen(false);
            setCloseMenuOpen((v) => !v);
          }}
        >
          <X size={13.5} strokeWidth={1.9} />
        </button>
      </div>

      {moreMenuOpen && overflowActions.length > 0 && (
        <div className="action-overflow-menu" role="menu">
          {overflowActions.map((action) => (
            <button
              key={action.id}
              type="button"
              role="menuitem"
              className="action-overflow-item"
              onClick={() => handleActionClick(action)}
            >
              <ActionIcon name={action.icon} size={14} />
              <span>{action.name}</span>
            </button>
          ))}
        </div>
      )}

      {closeMenuOpen && (
        <div className="action-close-menu" role="menu" aria-label="隐藏与屏蔽选项">
          <button
            type="button"
            role="menuitem"
            className="action-overflow-item"
            onClick={() => void forceClose()}
          >
            <EyeOff size={13.5} strokeWidth={1.9} />
            <span>仅本次隐藏</span>
          </button>
          {canBlacklistSource && (
            <button
              type="button"
              role="menuitem"
              className="action-overflow-item"
              onClick={() => void handleDisableInSourceApp()}
            >
              <Ban size={13.5} strokeWidth={1.9} />
              <span>在 {selection?.sourceApp} 中禁用</span>
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="action-overflow-item"
            onClick={() => void handlePauseGlobal()}
          >
            <Pause size={13.5} strokeWidth={1.9} />
            <span>暂停全局划词</span>
          </button>
        </div>
      )}
    </div>
  );
}
