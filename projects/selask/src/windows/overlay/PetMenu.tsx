/**
 * @brief Custom themed desktop pet context menu rendered inside the `overlay` window.
 */

import { useRef } from "react";
import { EyeOff, History, Pause, Play, Power, Settings } from "lucide-react";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { useOverlayStore } from "@/stores/overlayStore";
import type { PetMenuActionId } from "@/types/contract";

/** @brief Themed pet shortcut menu with pointer cursor and soft accent/danger hover feedback. */
export function PetMenu() {
  const selectionPaused = useAppStore((s) => s.config?.selectionPaused ?? false);
  const forceClose = useOverlayStore((s) => s.forceClose);
  const submittingRef = useRef(false);

  const handleSelect = async (actionId: PetMenuActionId): Promise<void> => {
    if (submittingRef.current) {
      return;
    }
    submittingRef.current = true;
    try {
      try {
        await forceClose();
      } catch {
        // Closing failure must not block executing the selected menu action.
      }
      try {
        await tauriIpc.petExecMenuAction(actionId);
      } catch {
        // Ignore transient IPC error after menu dismissal.
      }
    } finally {
      submittingRef.current = false;
    }
  };

  return (
    <div
      className="pet-menu-card"
      role="menu"
      aria-label="桌宠快捷菜单"
      onContextMenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        role="menuitem"
        className="pet-menu-item"
        onClick={() => void handleSelect("selask_toggle_pause")}
      >
        <span className="pet-menu-item-icon" aria-hidden="true">
          {selectionPaused ? <Play size={14} strokeWidth={2} /> : <Pause size={14} strokeWidth={2} />}
        </span>
        <span className="pet-menu-item-label">{selectionPaused ? "恢复划词" : "暂停划词"}</span>
        {selectionPaused && <span className="pet-menu-badge">已暂停</span>}
      </button>

      <button
        type="button"
        role="menuitem"
        className="pet-menu-item"
        onClick={() => void handleSelect("selask_open_history")}
      >
        <span className="pet-menu-item-icon" aria-hidden="true">
          <History size={14} strokeWidth={2} />
        </span>
        <span className="pet-menu-item-label">历史归档</span>
      </button>

      <button
        type="button"
        role="menuitem"
        className="pet-menu-item"
        onClick={() => void handleSelect("selask_open_settings")}
      >
        <span className="pet-menu-item-icon" aria-hidden="true">
          <Settings size={14} strokeWidth={2} />
        </span>
        <span className="pet-menu-item-label">设置</span>
      </button>

      <div className="pet-menu-sep" role="separator" />

      <button
        type="button"
        role="menuitem"
        className="pet-menu-item"
        onClick={() => void handleSelect("selask_hide_to_tray")}
      >
        <span className="pet-menu-item-icon" aria-hidden="true">
          <EyeOff size={14} strokeWidth={2} />
        </span>
        <span className="pet-menu-item-label">隐藏至托盘</span>
      </button>

      <button
        type="button"
        role="menuitem"
        className="pet-menu-item pet-menu-item-danger"
        onClick={() => void handleSelect("selask_quit")}
      >
        <span className="pet-menu-item-icon" aria-hidden="true">
          <Power size={14} strokeWidth={2} />
        </span>
        <span className="pet-menu-item-label">退出 SelAsk</span>
      </button>
    </div>
  );
}
