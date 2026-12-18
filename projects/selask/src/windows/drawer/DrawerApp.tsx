/**
 * @brief Slide-in settings and archived history drawer window (`label: "drawer"`).
 */

import { useCallback, useEffect, useRef, useState, type MouseEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { History, Settings, X } from "lucide-react";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import type { DrawerTab, SettingsSubTab } from "@/types/contract";
import { ActionsSettingsTab } from "@/windows/drawer/ActionsSettingsTab";
import { ApiSettingsTab } from "@/windows/drawer/ApiSettingsTab";
import { ArchiveSettingsTab } from "@/windows/drawer/ArchiveSettingsTab";
import { HistoryTab } from "@/windows/drawer/HistoryTab";
import { PetSettingsTab } from "@/windows/drawer/PetSettingsTab";
import { SystemSettingsTab } from "@/windows/drawer/SystemSettingsTab";
import "@/windows/drawer/drawer.css";

interface DrawerNotice {
  kind: "ok" | "err";
  message: string;
}

const SETTINGS_TABS: readonly { id: SettingsSubTab; label: string }[] = [
  { id: "pet", label: "外观" },
  { id: "api", label: "API" },
  { id: "actions", label: "动作" },
  { id: "archive", label: "归档" },
  { id: "blacklist", label: "黑名单" },
];

export interface DrawerAppProps {
  initialTab?: DrawerTab;
  initialSubTab?: SettingsSubTab;
  openSignal?: { tab: DrawerTab; subTab: SettingsSubTab | null; seq: number } | null;
}

/** @brief Floating rounded drawer card hosting settings (5 sub-tabs) and archived history. */
export function DrawerApp({ openSignal }: DrawerAppProps) {
  const ready = useAppStore((s) => s.ready);
  const setHistory = useAppStore((s) => s.setHistory);
  const setHistoryLoading = useAppStore((s) => s.setHistoryLoading);

  const [tab, setTab] = useState<DrawerTab>("settings");
  const [subTab, setSubTab] = useState<SettingsSubTab>("pet");
  const [notice, setNotice] = useState<DrawerNotice | null>(null);
  const noticeTimerRef = useRef<number | null>(null);

  const notify = useCallback((kind: "ok" | "err", message: string) => {
    setNotice({ kind, message });
    if (noticeTimerRef.current !== null) {
      window.clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = window.setTimeout(() => {
      setNotice(null);
      noticeTimerRef.current = null;
    }, 3000);
  }, []);

  const refreshHistory = useCallback(async () => {
    setHistoryLoading(true);
    try {
      const items = await tauriIpc.historyList();
      setHistory(items);
    } catch {
      // Keep prior snapshot if refresh fails transiently.
    } finally {
      setHistoryLoading(false);
    }
  }, [setHistory, setHistoryLoading]);

  useEffect(() => {
    if (!openSignal) {
      return;
    }
    setTab(openSignal.tab);
    if (openSignal.subTab) {
      setSubTab(openSignal.subTab);
    }
    if (openSignal.tab === "history") {
      void refreshHistory();
    }
  }, [openSignal, refreshHistory]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        void tauriIpc.drawerHide();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const switchTab = (next: DrawerTab): void => {
    setTab(next);
    if (next === "history") {
      void refreshHistory();
    }
  };

  const handleHeadMouseDown = (event: MouseEvent<HTMLDivElement>): void => {
    if (event.button !== 0) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (target?.closest("button, input, select, textarea, a")) {
      return;
    }
    void getCurrentWindow().startDragging().catch(() => {});
  };

  return (
    <div className="drawer-root">
      <div className="drawer-card" role="dialog" aria-label="SelAsk 设置与历史归档">
        <div className="drawer-head" onMouseDown={handleHeadMouseDown}>
          <div className="drawer-tabs">
            <button
              type="button"
              className={`sa-btn ${tab === "settings" ? "sa-btn-primary" : ""}`.trim()}
              onClick={() => switchTab("settings")}
            >
              <Settings size={13.5} strokeWidth={1.8} />
              <span>设置</span>
            </button>
            <button
              type="button"
              className={`sa-btn ${tab === "history" ? "sa-btn-primary" : ""}`.trim()}
              onClick={() => switchTab("history")}
            >
              <History size={13.5} strokeWidth={1.8} />
              <span>历史归档</span>
            </button>
          </div>
          <button
            type="button"
            className="icon-sm"
            title="关闭"
            aria-label="关闭抽屉"
            onClick={() => void tauriIpc.drawerHide()}
          >
            <X size={13.5} strokeWidth={1.9} />
          </button>
        </div>

        {notice && (
          <div
            className={`drawer-notice ${notice.kind === "ok" ? "drawer-notice-ok" : "drawer-notice-err"}`}
            role="status"
          >
            <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              {notice.message}
            </span>
            <button
              type="button"
              style={{
                border: "none",
                background: "transparent",
                color: "inherit",
                cursor: "pointer",
                padding: 0,
                display: "inline-flex",
                flexShrink: 0,
              }}
              onClick={() => setNotice(null)}
            >
              <X size={12} />
            </button>
          </div>
        )}

        <div className="drawer-body sa-scroll">
          {!ready ? (
            <div className="wire-box history-empty">正在加载配置...</div>
          ) : tab === "history" ? (
            <HistoryTab notify={notify} />
          ) : (
            <>
              <div className="sub-tabs" role="tablist" aria-label="设置分类">
                {SETTINGS_TABS.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    role="tab"
                    aria-selected={subTab === item.id}
                    className={`sa-btn ${subTab === item.id ? "sa-btn-primary" : ""}`.trim()}
                    onClick={() => setSubTab(item.id)}
                  >
                    <span>{item.label}</span>
                  </button>
                ))}
              </div>

              {subTab === "pet" && <PetSettingsTab notify={notify} />}
              {subTab === "api" && <ApiSettingsTab notify={notify} />}
              {subTab === "actions" && <ActionsSettingsTab notify={notify} />}
              {subTab === "archive" && <ArchiveSettingsTab notify={notify} />}
              {subTab === "blacklist" && <SystemSettingsTab notify={notify} />}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
