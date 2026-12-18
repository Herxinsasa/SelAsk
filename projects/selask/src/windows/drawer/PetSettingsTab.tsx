/**
 * @brief Pet gallery selector, custom pet template export/import, and single-row theme switcher.
 */

import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, Trash2, Upload } from "lucide-react";
import { PixelPet } from "@/components/PixelPet";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError, type ThemeMode } from "@/types/contract";
import { withDrawerDialogGuard } from "@/windows/drawer/dialogGuard";

interface PetSettingsTabProps {
  notify: (kind: "ok" | "err", message: string) => void;
}

const THEME_OPTIONS: readonly { value: ThemeMode; label: string }[] = [
  { value: "light", label: "暖白" },
  { value: "white", label: "纯白" },
  { value: "dark", label: "暗夜" },
  { value: "system", label: "跟随" },
];

/** @brief Settings sub-tab for built-in/custom pixel pets and appearance theme. */
export function PetSettingsTab({ notify }: PetSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const pets = useAppStore((s) => s.pets);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState(false);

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
      notify("ok", "已删除自定义宠物");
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

      <div className="wire-box">
        <div style={{ fontWeight: 500, marginBottom: 8, fontSize: 12.5 }}>
          选择桌面像素宠物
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

      <div className="wire-box">
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>自定义宠物</strong>
          <div className="btn-group">
            <button
              type="button"
              className="sa-btn"
              disabled={exporting}
              onClick={() => void handleExportTemplate()}
            >
              <Download size={13} />
              <span>{exporting ? "导出中" : "导出模板"}</span>
            </button>
            <button
              type="button"
              className="sa-btn sa-btn-primary"
              disabled={importing}
              onClick={() => void handleImport()}
            >
              <Upload size={13} />
              <span>{importing ? "导入中" : "导入"}</span>
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
