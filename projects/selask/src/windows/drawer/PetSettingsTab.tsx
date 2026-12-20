/**
 * @brief General settings tab: appearance theme, core toggles, pixel pet gallery, and data directory.
 */

import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, RefreshCw, Trash2, Upload } from "lucide-react";
import { PixelPet } from "@/components/PixelPet";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError, type ThemeMode, type ToastKind } from "@/types/contract";
import { withDrawerDialogGuard } from "@/windows/drawer/dialogGuard";

interface PetSettingsTabProps {
  notify: (kind: ToastKind, message: string) => void;
  pendingDataDir: string | null;
  onPendingDataDirChange: (dir: string | null) => void;
}

const THEME_OPTIONS: readonly { value: ThemeMode; label: string }[] = [
  { value: "light", label: "暖白" },
  { value: "white", label: "纯白" },
  { value: "dark", label: "暗夜" },
  { value: "system", label: "跟随" },
];

/** @brief General settings sub-tab consolidating theme, switches, pixel pets, and storage paths. */
export function PetSettingsTab({
  notify,
  pendingDataDir,
  onPendingDataDirChange,
}: PetSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const pets = useAppStore((s) => s.pets);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [busyAutostart, setBusyAutostart] = useState(false);
  const [changingDir, setChangingDir] = useState(false);

  if (!config) {
    return null;
  }

  const builtinPets = pets.filter((p) => p.builtin);
  const customPets = pets.filter((p) => !p.builtin);

  const selectPet = async (petId: string): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ activePetId: petId });
      notify("ok", "已切换桌面像素宠物");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleExportTemplate = async (): Promise<void> => {
    if (exporting) {
      return;
    }
    try {
      const targetDir = await withDrawerDialogGuard(() =>
        openDialog({
          directory: true,
          multiple: false,
          title: "选择导出自定义宠物模板目录",
        }),
      );
      if (!targetDir || typeof targetDir !== "string") {
        return;
      }
      setExporting(true);
      await tauriIpc.petExportTemplate(targetDir);
      notify("ok", "已导出宠物模板与制作规范");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setExporting(false);
    }
  };

  const handleImport = async (): Promise<void> => {
    if (importing) {
      return;
    }
    try {
      const selected = await withDrawerDialogGuard(() =>
        openDialog({
          directory: false,
          multiple: false,
          title: "选择自定义宠物清单 (pet.json)",
          filters: [{ name: "Pet Manifest", extensions: ["json"] }],
        }),
      );
      if (!selected || typeof selected !== "string") {
        return;
      }
      setImporting(true);
      const res = await tauriIpc.petImportPack(selected);
      notify("ok", `已导入自定义宠物：${res.pet.name}`);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setImporting(false);
    }
  };

  const handleDeleteCustom = async (petId: string): Promise<void> => {
    try {
      await tauriIpc.petDeleteCustom(petId);
      setConfirmDeleteId(null);
      notify("info", "已删除自定义宠物");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleThemeChange = async (theme: ThemeMode): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ theme });
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleTogglePaused = async (): Promise<void> => {
    const nextPaused = !config.selectionPaused;
    try {
      await tauriIpc.configUpdateGeneral({ selectionPaused: nextPaused });
      notify(nextPaused ? "warn" : "ok", nextPaused ? "已暂停全局划词" : "已恢复全局划词");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleToggleAutostart = async (): Promise<void> => {
    if (busyAutostart) {
      return;
    }
    setBusyAutostart(true);
    try {
      const next = !config.autostartEnabled;
      await tauriIpc.systemSetAutostart(next);
      notify(next ? "ok" : "info", next ? "已开启开机自启动" : "已关闭开机自启动");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setBusyAutostart(false);
    }
  };

  const handleOpenPath = async (dir: string): Promise<void> => {
    try {
      await tauriIpc.systemOpenPath(dir);
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleChangeDataDir = async (): Promise<void> => {
    if (changingDir || config.isPortable) {
      return;
    }
    try {
      const selected = await withDrawerDialogGuard(() =>
        openDialog({
          directory: true,
          multiple: false,
          title: "选择新的配置与数据目录",
          defaultPath: pendingDataDir ?? config.dataDir,
        }),
      );
      if (!selected || typeof selected !== "string") {
        return;
      }
      setChangingDir(true);
      const nextDir = await tauriIpc.systemChangeDataDir(selected);
      onPendingDataDirChange(nextDir);
      notify("warn", "已迁移数据至新目录，重启后生效");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setChangingDir(false);
    }
  };

  const handleRestart = async (): Promise<void> => {
    try {
      await tauriIpc.systemRestart();
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  return (
    <>
      <div className="wire-box">
        <div className="wire-row">
          <strong style={{ fontSize: 12.5, whiteSpace: "nowrap" }}>外观主题</strong>
          <div className="theme-seg" role="radiogroup" aria-label="外观主题">
            {THEME_OPTIONS.map((opt) => (
              <button
                key={opt.value}
                type="button"
                role="radio"
                aria-checked={config.theme === opt.value}
                className={`theme-seg-btn ${config.theme === opt.value ? "active" : ""}`.trim()}
                onClick={() => void handleThemeChange(opt.value)}
              >
                <span>{opt.label}</span>
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="wire-box field-stack" style={{ gap: 10 }}>
        <div className="wire-row">
          <div>
            <strong style={{ fontSize: 12.5 }}>暂停全局划词</strong>
            <div className="wire-sub">开启后拖选文字不弹出工作条</div>
          </div>
          <button
            type="button"
            role="switch"
            aria-label="暂停全局划词"
            aria-checked={config.selectionPaused}
            className={`toggle-switch ${config.selectionPaused ? "on" : ""}`.trim()}
            onClick={() => void handleTogglePaused()}
          >
            <span className="toggle-knob" />
          </button>
        </div>

        <div className="wire-sep" />

        <div className="wire-row">
          <div>
            <strong style={{ fontSize: 12.5 }}>开机自启动</strong>
            <div className="wire-sub">
              {config.isPortable ? "便携版换电脑后需重新开启" : "登录 Windows 时自动运行"}
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-label="开机自启动"
            disabled={busyAutostart}
            aria-checked={config.autostartEnabled}
            className={`toggle-switch ${config.autostartEnabled ? "on" : ""}`.trim()}
            onClick={() => void handleToggleAutostart()}
          >
            <span className="toggle-knob" />
          </button>
        </div>
      </div>

      <div className="wire-box">
        <div className="wire-row" style={{ marginBottom: 8 }}>
          <strong style={{ fontSize: 12.5 }}>桌面像素宠物</strong>
          <div className="btn-group">
            <button
              type="button"
              className="icon-sm"
              disabled={exporting}
              onClick={() => void handleExportTemplate()}
            >
              <Download size={12} />
              <span>{exporting ? "导出中" : "导出模板"}</span>
            </button>
            <button
              type="button"
              className="icon-sm"
              disabled={importing}
              onClick={() => void handleImport()}
            >
              <Upload size={12} />
              <span>{importing ? "导入中" : "导入"}</span>
            </button>
          </div>
        </div>

        <div className="mini-pet-grid">
          {builtinPets.map((pet) => {
            const isSelected = pet.id === config.activePetId;
            return (
              <button
                key={pet.id}
                type="button"
                className={`pet-pick-item ${isSelected ? "selected" : ""}`.trim()}
                onClick={() => void selectPet(pet.id)}
              >
                <PixelPet petId={pet.id} pets={pets} state="idle" size={32} />
                <div style={{ minWidth: 0 }}>
                  <div className="pet-pick-name">{pet.name}</div>
                  <div className="pet-pick-meta">{isSelected ? "当前使用中" : "点击切换"}</div>
                </div>
              </button>
            );
          })}
        </div>

        {customPets.map((pet) => {
          const isSelected = pet.id === config.activePetId;
          return (
            <div key={pet.id}>
              <div className="pet-custom-row">
                <button
                  type="button"
                  className={`pet-pick-item ${isSelected ? "selected" : ""}`.trim()}
                  onClick={() => void selectPet(pet.id)}
                >
                  <PixelPet petId={pet.id} pets={pets} state="idle" size={32} />
                  <div style={{ minWidth: 0 }}>
                    <div className="pet-pick-name">{pet.name}</div>
                    <div className="pet-pick-meta">
                      自定义 · {pet.fps} fps{isSelected ? " · 使用中" : ""}
                    </div>
                  </div>
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  title="删除自定义宠物"
                  aria-label={`删除 ${pet.name}`}
                  onClick={() => setConfirmDeleteId(pet.id)}
                >
                  <Trash2 size={13} />
                </button>
              </div>
              {confirmDeleteId === pet.id && (
                <div className="confirm-modal-inline">
                  <span>确认删除「{pet.name}」？</span>
                  <span className="btn-group">
                    <button
                      type="button"
                      className="icon-sm"
                      onClick={() => setConfirmDeleteId(null)}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      className="icon-sm icon-sm-danger"
                      onClick={() => void handleDeleteCustom(pet.id)}
                    >
                      确认
                    </button>
                  </span>
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div className="wire-box field-stack" style={{ gap: 8 }}>
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>数据与目录</strong>
          <span className="sa-badge">{config.isPortable ? "便携免安装版" : "标准安装版"}</span>
        </div>

        <div className="field-stack" style={{ gap: 4 }}>
          <div className="wire-row">
            <span className="wire-sub" style={{ marginTop: 0 }}>
              配置与数据目录
            </span>
            <div className="btn-group">
              <button
                type="button"
                className="icon-sm"
                onClick={() => void handleOpenPath(pendingDataDir ?? config.dataDir)}
              >
                <FolderOpen size={11.5} />
                <span>打开</span>
              </button>
              {!config.isPortable && (
                <button
                  type="button"
                  className="icon-sm"
                  disabled={changingDir}
                  onClick={() => void handleChangeDataDir()}
                >
                  <span>{changingDir ? "迁移中" : "更改"}</span>
                </button>
              )}
            </div>
          </div>
          <div className="data-dir-path mono-text selectable">{pendingDataDir ?? config.dataDir}</div>
        </div>

        {pendingDataDir && (
          <div className="restart-banner">
            <span>目录已迁移，重启后生效</span>
            <button type="button" className="icon-sm" onClick={() => void handleRestart()}>
              <RefreshCw size={11.5} />
              <span>立即重启</span>
            </button>
          </div>
        )}

        <div className="wire-row">
          <span className="wire-sub" style={{ marginTop: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            安装目录：<span className="mono-text selectable">{config.appDir}</span>
          </span>
          <button
            type="button"
            className="icon-sm"
            onClick={() => void handleOpenPath(config.appDir)}
          >
            <span>打开</span>
          </button>
        </div>
      </div>
    </>
  );
}
