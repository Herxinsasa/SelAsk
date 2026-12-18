/**
 * @brief Floating selection action bar (1:1 aligned with approved UI prototype).
 */

import { useMemo } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronDown, Copy, GripVertical, X } from "lucide-react";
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

  const handleCopyClick = async (): Promise<void> => {
    if (!selection) {
      return;
    }
    const ok = await copyText(selection.text);
    await forceClose();
    if (ok) {
      await tauriIpc.overlayShowToast("已复制选中原文");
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
            onClick={() => setMoreMenuOpen(!moreMenuOpen)}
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
          className="act-btn act-btn-icon"
          title="关闭"
          aria-label="关闭动作条"
          onClick={() => void forceClose()}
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
    </div>
  );
}
