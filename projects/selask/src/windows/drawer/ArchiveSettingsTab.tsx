/**
 * @brief Simplified local Markdown archive directory, live daily filename preview, and templates.
 */

import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  ChevronRight,
  FolderOpen,
  HelpCircle,
  RotateCcw,
  Save,
  Upload,
} from "lucide-react";
import { RoundedSelect, type SelectOption } from "@/components/RoundedSelect";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError, type ArchiveConfig, type ToastKind } from "@/types/contract";
import { withDrawerDialogGuard } from "@/windows/drawer/dialogGuard";

interface ArchiveSettingsTabProps {
  notify: (kind: ToastKind, message: string) => void;
}

const PLACEHOLDERS = [
  "{{date}}",
  "{{time}}",
  "{{saved_at}}",
  "{{quote}}",
  "{{source_app}}",
  "{{source_title}}",
  "{{source_url}}",
  "{{action_name}}",
  "{{ai_note}}",
  "{{qa}}",
  "{{reflection}}",
] as const;

const DATE_SUFFIX = "{{date}}.md";

const TEMPLATE_PRESETS: readonly { id: string; label: string; content: string }[] = [
  {
    id: "full",
    label: "完整笔记",
    content: [
      "## {{saved_at}} · {{action_name}}",
      "",
      "- **来源**：{{source_title}}（{{source_app}}）{{source_url}}",
      "- **时间**：{{date}} {{time}}",
      "",
      "### 引用原文",
      "",
      "> {{quote}}",
      "",
      "### AI 注解",
      "",
      "{{ai_note}}",
      "",
      "### 追问记录",
      "",
      "{{qa}}",
      "",
      "### 个人感悟",
      "",
      "{{reflection}}",
      "",
      "---",
      "",
    ].join("\n"),
  },
  {
    id: "compact",
    label: "简洁卡片",
    content: [
      "### {{time}} · {{source_title}}",
      "",
      "> {{quote}}",
      "",
      "{{ai_note}}",
      "",
      "{{qa}}",
      "",
      "- **感悟**：{{reflection}}",
      "- **来源**：{{source_app}} {{source_url}}",
      "",
      "---",
      "",
    ].join("\n"),
  },
  {
    id: "quote_only",
    label: "纯原文摘录",
    content: [
      "> {{quote}}",
      "",
      "- {{saved_at}} · {{source_title}}",
      "- 笔记：{{reflection}}",
      "",
      "---",
      "",
    ].join("\n"),
  },
];

function formatTodayDate(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function extractFilenamePrefix(template: string): string | null {
  const trimmed = template.trim();
  if (!trimmed.endsWith(DATE_SUFFIX)) {
    return null;
  }
  return trimmed.slice(0, trimmed.length - DATE_SUFFIX.length);
}

/** @brief Settings sub-tab editing `ArchiveConfig` with live filename preview and tooltip help. */
export function ArchiveSettingsTab({ notify }: ArchiveSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const archive = config?.archive;
  const profiles = config?.apiProfiles ?? [];
  const defaultProfile =
    profiles.find((p) => p.id === config?.defaultProfileId) ??
    profiles.find((p) => !p.keyDecryptFailed);

  const [draft, setDraft] = useState<ArchiveConfig | null>(archive ? { ...archive } : null);
  const lastArchiveSigRef = useRef<string>(archive ? JSON.stringify(archive) : "");
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [saving, setSaving] = useState(false);
  const [importing, setImporting] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);

  useEffect(() => {
    if (!archive) {
      return;
    }
    const sig = JSON.stringify(archive);
    if (sig !== lastArchiveSigRef.current) {
      lastArchiveSigRef.current = sig;
      setDraft({ ...archive });
    }
  }, [archive]);

  if (!draft) {
    return null;
  }

  const pickDirectory = async (): Promise<void> => {
    try {
      const selected = await withDrawerDialogGuard(() =>
        openDialog({
          directory: true,
          multiple: false,
          title: "选择本地 Markdown 归档目录",
          defaultPath: draft.rootDir || undefined,
        }),
      );
      if (selected && typeof selected === "string") {
        setDraft((prev) => (prev ? { ...prev, rootDir: selected } : prev));
      }
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleImportTemplate = async (): Promise<void> => {
    if (importing) {
      return;
    }
    try {
      const selected = await withDrawerDialogGuard(() =>
        openDialog({
          directory: false,
          multiple: false,
          title: "选择自定义 Markdown 模板文件",
          filters: [{ name: "Markdown / Text", extensions: ["md", "txt"] }],
        }),
      );
      if (!selected || typeof selected !== "string") {
        return;
      }
      setImporting(true);
      const imported = await tauriIpc.archiveImportTemplate(selected);
      setDraft((prev) => (prev ? { ...prev, contentTemplate: imported.content } : prev));
      setShowAdvanced(true);
      notify("warn", `已导入模板「${imported.fileName}」，请点击保存`);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setImporting(false);
    }
  };

  const handleSave = async (): Promise<void> => {
    if (saving) {
      return;
    }
    setSaving(true);
    try {
      await tauriIpc.configUpdateGeneral({ archive: draft });
      notify("ok", "归档设置已保存");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setSaving(false);
    }
  };

  const handleResetTemplate = async (): Promise<void> => {
    try {
      const updated = await tauriIpc.configResetDefaults("archive_template");
      lastArchiveSigRef.current = JSON.stringify(updated.archive);
      setDraft({ ...updated.archive });
      setConfirmReset(false);
      notify("ok", "已恢复默认归档模板");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const matchedPreset = TEMPLATE_PRESETS.find((p) => p.content === draft.contentTemplate)?.id;
  const filenamePrefix = extractFilenamePrefix(draft.filenameTemplate);
  const today = formatTodayDate();
  const previewFilename = draft.filenameTemplate.trim().replaceAll("{{date}}", today);

  const modelOptions: SelectOption[] = [
    {
      value: "",
      label: defaultProfile ? `跟随默认模型 · ${defaultProfile.name}` : "跟随默认模型",
    },
    ...profiles.map((p) => ({
      value: p.id,
      label: p.keyDecryptFailed ? `${p.name}（密钥异常）` : p.name,
    })),
  ];

  return (
    <div className="field-stack" style={{ gap: 10 }}>
      <div className="wire-box field-stack" style={{ gap: 10 }}>
        <strong style={{ fontSize: 12.5 }}>存储位置</strong>

        <label className="field-label">
          <span>归档目录</span>
          <div className="inline-input-row">
            <input
              className="sa-input selectable mono-text"
              value={draft.rootDir}
              onChange={(e) => setDraft({ ...draft, rootDir: e.target.value })}
            />
            <button
              type="button"
              className="sa-btn"
              title="选择目录"
              onClick={() => void pickDirectory()}
            >
              <FolderOpen size={13} />
              <span>选择</span>
            </button>
          </div>
        </label>

        {filenamePrefix !== null ? (
          <div className="field-stack" style={{ gap: 5 }}>
            <label className="field-label">
              <span>文件名前缀（可选）</span>
              <input
                className="sa-input selectable mono-text"
                placeholder="例如：学习-（留空则按当天日期命名）"
                value={filenamePrefix}
                onChange={(e) =>
                  setDraft({ ...draft, filenameTemplate: `${e.target.value}${DATE_SUFFIX}` })
                }
              />
            </label>
            <div className="archive-preview-row">
              <span>今日将追加至</span>
              <span className="archive-preview-name mono-text">{previewFilename}</span>
            </div>
          </div>
        ) : (
          <div className="field-stack" style={{ gap: 5 }}>
            <label className="field-label">
              <span>文件名格式</span>
              <input
                className="sa-input selectable mono-text"
                value={draft.filenameTemplate}
                onChange={(e) => setDraft({ ...draft, filenameTemplate: e.target.value })}
              />
            </label>
            <div className="archive-preview-row">
              <span>今日将追加至</span>
              <span className="archive-preview-name mono-text">{previewFilename}</span>
            </div>
          </div>
        )}
      </div>

      <div className="wire-box field-stack" style={{ gap: 10 }}>
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>笔记格式</strong>
          <button
            type="button"
            className="icon-sm"
            disabled={importing}
            onClick={() => void handleImportTemplate()}
          >
            <Upload size={12} />
            <span>{importing ? "读取中" : "导入 .md"}</span>
          </button>
        </div>

        <div className="preset-seg" role="radiogroup" aria-label="笔记格式预设">
          {TEMPLATE_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              role="radio"
              aria-checked={matchedPreset === preset.id}
              className={`theme-seg-btn ${matchedPreset === preset.id ? "active" : ""}`.trim()}
              onClick={() => {
                setDraft({ ...draft, contentTemplate: preset.content });
                notify("warn", `已套用「${preset.label}」，请点击保存`);
              }}
            >
              {preset.label}
            </button>
          ))}
        </div>

        <div className="field-label">
          <span>直归档注解模型</span>
          <RoundedSelect
            value={draft.annotationProfileId ?? ""}
            options={modelOptions}
            onChange={(val) =>
              setDraft({
                ...draft,
                annotationProfileId: val ? val : null,
              })
            }
          />
        </div>

        <div className="adv-toggle-row">
          <button
            type="button"
            className="collapse-toggle"
            onClick={() => setShowAdvanced((v) => !v)}
          >
            <span>高级模板编辑</span>
            {showAdvanced ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
          </button>
          <span className="help-tip-wrap">
            <button
              type="button"
              className="help-tip-btn"
              aria-label="查看高级模板编辑说明"
            >
              <HelpCircle size={13.5} strokeWidth={1.9} />
            </button>
            <span className="help-tip-pop" role="tooltip">
              用于自定义归档写入 Markdown 的排版结构（可用变量）与直归档 AI 注解提示词；平时直接选上方预设即可。
            </span>
          </span>
        </div>

        {showAdvanced && (
          <div className="field-stack">
            <label className="field-label">
              <span>Markdown 内容模板</span>
              <textarea
                rows={6}
                className="sa-textarea sa-textarea-mono selectable"
                value={draft.contentTemplate}
                onChange={(e) => setDraft({ ...draft, contentTemplate: e.target.value })}
              />
            </label>
            <div>
              <div style={{ fontSize: 11, color: "var(--muted)" }}>可用变量：</div>
              <div className="placeholder-chips">
                {PLACEHOLDERS.map((token) => (
                  <span key={token} className="placeholder-chip">
                    {token}
                  </span>
                ))}
              </div>
            </div>

            <label className="field-label">
              <span>直归档注解 Prompt</span>
              <textarea
                rows={2}
                className="sa-textarea selectable"
                value={draft.annotationPrompt}
                onChange={(e) => setDraft({ ...draft, annotationPrompt: e.target.value })}
              />
            </label>
          </div>
        )}
      </div>

      <div className="section-foot">
        <button type="button" className="sa-btn" onClick={() => setConfirmReset(true)}>
          <RotateCcw size={13} />
          <span>恢复默认</span>
        </button>
        <button
          type="button"
          className="sa-btn sa-btn-primary"
          disabled={saving}
          onClick={() => void handleSave()}
        >
          <Save size={13} />
          <span>{saving ? "保存中..." : "保存"}</span>
        </button>
      </div>

      {confirmReset && (
        <div className="confirm-modal-inline">
          <span>恢复默认模板与注解 Prompt？</span>
          <span className="btn-group">
            <button type="button" className="icon-sm" onClick={() => setConfirmReset(false)}>
              取消
            </button>
            <button
              type="button"
              className="icon-sm icon-sm-danger"
              onClick={() => void handleResetTemplate()}
            >
              确认
            </button>
          </span>
        </div>
      )}
    </div>
  );
}
