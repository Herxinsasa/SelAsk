/**
 * @brief Dedicated process blacklist tab with running-app picker and fixed-height scrollable list.
 */

import { useState, type KeyboardEvent } from "react";
import { AppWindow, ChevronDown, ChevronUp, Plus, RefreshCw, X } from "lucide-react";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError, type RunningAppItem, type ToastKind } from "@/types/contract";

interface SystemSettingsTabProps {
  notify: (kind: ToastKind, message: string) => void;
}

/** @brief Pure blacklist sub-tab supporting manual input, running-app quick pick, and hover delete. */
export function SystemSettingsTab({ notify }: SystemSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const [newProc, setNewProc] = useState("");
  const [pickerOpen, setPickerOpen] = useState(false);
  const [loadingApps, setLoadingApps] = useState(false);
  const [runningApps, setRunningApps] = useState<RunningAppItem[]>([]);

  if (!config) {
    return null;
  }

  const updateBlacklist = async (next: string[], feedback?: { kind: ToastKind; text: string }): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ blacklist: next });
      if (feedback) {
        notify(feedback.kind, feedback.text);
      }
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const addProcessName = (raw: string): void => {
    const trimmed = raw.trim().toLowerCase();
    if (!trimmed) {
      return;
    }
    const normalized = trimmed.endsWith(".exe") ? trimmed : `${trimmed}.exe`;
    if (config.blacklist.some((item) => item.toLowerCase() === normalized)) {
      notify("warn", `${normalized} 已在黑名单中`);
      setNewProc("");
      return;
    }
    setNewProc("");
    void updateBlacklist([...config.blacklist, normalized], {
      kind: "ok",
      text: `已屏蔽 ${normalized}`,
    });
  };

  const handleAdd = (): void => {
    addProcessName(newProc);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === "Enter") {
      event.preventDefault();
      handleAdd();
    }
  };

  const handleRemove = (name: string): void => {
    void updateBlacklist(
      config.blacklist.filter((item) => item !== name),
      { kind: "info", text: `已移除 ${name}` },
    );
  };

  const loadRunningApps = async (): Promise<void> => {
    setLoadingApps(true);
    try {
      const items = await tauriIpc.systemListRunningApps();
      setRunningApps(items);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setLoadingApps(false);
    }
  };

  const togglePicker = (): void => {
    const next = !pickerOpen;
    setPickerOpen(next);
    if (next) {
      void loadRunningApps();
    }
  };

  const availableApps = runningApps.filter(
    (app) => !config.blacklist.some((item) => item.toLowerCase() === app.processName.toLowerCase()),
  );

  return (
    <div className="field-stack" style={{ gap: 10 }}>
      <div className="wire-box field-stack" style={{ gap: 8 }}>
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>添加屏蔽进程</strong>
          <button type="button" className="icon-sm" onClick={togglePicker}>
            <AppWindow size={12} />
            <span>从运行中应用选择</span>
            {pickerOpen ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
          </button>
        </div>

        <div className="inline-input-row">
          <input
            className="sa-input selectable mono-text"
            placeholder="输入进程名，如 cs2.exe"
            value={newProc}
            onChange={(e) => setNewProc(e.target.value)}
            onKeyDown={handleKeyDown}
          />
          <button type="button" className="sa-btn sa-btn-primary" onClick={handleAdd}>
            <Plus size={13} />
            <span>添加</span>
          </button>
        </div>

        {pickerOpen && (
          <div className="running-app-panel">
            <div className="running-app-head">
              <span>点击直接加入黑名单</span>
              <button
                type="button"
                className="icon-sm"
                disabled={loadingApps}
                onClick={() => void loadRunningApps()}
              >
                <RefreshCw size={11} />
                <span>{loadingApps ? "刷新中" : "刷新"}</span>
              </button>
            </div>

            {loadingApps ? (
              <div className="running-app-empty">正在读取运行中应用...</div>
            ) : availableApps.length === 0 ? (
              <div className="running-app-empty">暂无可添加的运行中桌面应用</div>
            ) : (
              <div className="running-app-list sa-scroll">
                {availableApps.map((app) => (
                  <button
                    key={app.processName}
                    type="button"
                    className="running-app-item"
                    onClick={() => addProcessName(app.processName)}
                  >
                    <span className="running-app-proc mono-text">{app.processName}</span>
                    <span className="running-app-title">{app.windowTitle}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="wire-box field-stack" style={{ gap: 8 }}>
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>已屏蔽应用</strong>
          <span className="sa-badge mono-text">{config.blacklist.length}</span>
        </div>

        <div className="bl-scroll-box sa-scroll">
          {config.blacklist.length === 0 ? (
            <div className="bl-empty">
              暂无屏蔽应用；也可在划词工作条点击 × 一键禁用当前应用
            </div>
          ) : (
            config.blacklist.map((proc) => (
              <div key={proc} className="bl-row">
                <span className="mono-text bl-proc-name">{proc}</span>
                <button
                  type="button"
                  className="bl-del-btn"
                  title={`移除 ${proc}`}
                  aria-label={`移除 ${proc}`}
                  onClick={() => handleRemove(proc)}
                >
                  <X size={13} strokeWidth={2} />
                </button>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
