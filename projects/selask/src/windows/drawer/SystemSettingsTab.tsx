/**
 * @brief Process blacklist, Windows autostart toggle, and install/config directory paths.
 */

import { useState, type KeyboardEvent } from "react";
import { Plus, X } from "lucide-react";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError } from "@/types/contract";

interface SystemSettingsTabProps {
  notify: (kind: "ok" | "err", message: string) => void;
}

/** @brief Settings sub-tab for process blacklist and system/autostart preferences. */
export function SystemSettingsTab({ notify }: SystemSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const [newProc, setNewProc] = useState("");
  const [busyAutostart, setBusyAutostart] = useState(false);

  if (!config) {
    return null;
  }

  const updateBlacklist = async (next: string[]): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ blacklist: next });
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleAdd = (): void => {
    const trimmed = newProc.trim().toLowerCase();
    if (!trimmed) {
      return;
    }
    const normalized = trimmed.endsWith(".exe") ? trimmed : `${trimmed}.exe`;
    if (config.blacklist.includes(normalized)) {
      setNewProc("");
      return;
    }
    setNewProc("");
    void updateBlacklist([...config.blacklist, normalized]);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === "Enter") {
      event.preventDefault();
      handleAdd();
    }
  };

  const handleRemove = (name: string): void => {
    void updateBlacklist(config.blacklist.filter((item) => item !== name));
  };

  const handleToggleAutostart = async (): Promise<void> => {
    if (busyAutostart) {
      return;
    }
    setBusyAutostart(true);
    try {
      await tauriIpc.systemSetAutostart(!config.autostartEnabled);
      notify("ok", !config.autostartEnabled ? "已开启开机自启" : "已关闭开机自启");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setBusyAutostart(false);
    }
  };

  const handleTogglePaused = async (): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ selectionPaused: !config.selectionPaused });
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  return (
    <div className="field-stack" style={{ gap: 10 }}>
      <div className="wire-box field-stack">
        <div style={{ fontWeight: 600, fontSize: 12.5 }}>应用黑名单</div>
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

        {config.blacklist.length === 0 ? (
          <div className="wire-sub">当前黑名单为空。</div>
        ) : (
          <div className="field-stack" style={{ gap: 6, marginTop: 2 }}>
            {config.blacklist.map((proc) => (
              <div key={proc} className="wire-row">
                <span className="mono-text">{proc}</span>
                <button
                  type="button"
                  className="icon-sm"
                  onClick={() => handleRemove(proc)}
                >
                  <X size={11.5} />
                  <span>移除</span>
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="wire-box field-stack" style={{ gap: 10 }}>
        <div className="wire-row">
          <div>
            <strong style={{ fontSize: 12.5 }}>暂停全局划词</strong>
            <div className="wire-sub">开启后拖选文字不弹出动作条</div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={config.selectionPaused}
            className={`toggle-switch ${config.selectionPaused ? "on" : ""}`.trim()}
            onClick={() => void handleTogglePaused()}
          >
            <span className="toggle-knob" />
          </button>
        </div>

        <div className="wire-row">
          <div>
            <strong style={{ fontSize: 12.5 }}>开机自启动</strong>
            <div className="wire-sub">
              {config.isPortable
                ? "便携版换电脑后需手动重新开启"
                : "跟随当前用户登录自动启动"}
            </div>
          </div>
          <button
            type="button"
            role="switch"
            disabled={busyAutostart}
            aria-checked={config.autostartEnabled}
            className={`toggle-switch ${config.autostartEnabled ? "on" : ""}`.trim()}
            onClick={() => void handleToggleAutostart()}
          >
            <span className="toggle-knob" />
          </button>
        </div>
      </div>

      <div className="wire-box field-stack" style={{ gap: 6 }}>
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>运行信息</strong>
          <span className="sa-badge">{config.isPortable ? "便携免安装版" : "标准安装版"}</span>
        </div>
        <div className="wire-sub">
          程序安装目录：<span className="mono-text selectable">{config.appDir}</span>
        </div>
        <div className="wire-sub">
          配置与数据目录：<span className="mono-text selectable">{config.dataDir}</span>
        </div>
      </div>
    </div>
  );
}
