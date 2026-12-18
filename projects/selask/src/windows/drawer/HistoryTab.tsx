/**
 * @brief Archived Markdown history tab inside the drawer window.
 */

import { useState } from "react";
import { ChevronDown, ChevronRight, ExternalLink, FolderOpen } from "lucide-react";
import { PixelPet } from "@/components/PixelPet";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { toAppError } from "@/types/contract";

interface HistoryTabProps {
  notify: (kind: "ok" | "err", message: string) => void;
}

function fileBaseName(filePath: string): string {
  const parts = filePath.split(/[\\/]/);
  return parts[parts.length - 1] || filePath;
}

function shortTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) {
    return iso;
  }
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** @brief Lists up to 500 archived entries with expandable snapshot preview and Explorer actions. */
export function HistoryTab({ notify }: HistoryTabProps) {
  const history = useAppStore((s) => s.history);
  const loading = useAppStore((s) => s.historyLoading);
  const activePetId = useAppStore((s) => s.config?.activePetId ?? "octo");
  const pets = useAppStore((s) => s.pets);
  const [expandedId, setExpandedId] = useState<string | null>(null);

  const handleOpenFile = async (entryId: string): Promise<void> => {
    try {
      await tauriIpc.historyOpenFile(entryId);
    } catch (err) {
      const appErr = toAppError(err);
      notify("err", appErr.message);
    }
  };

  const handleRevealDir = async (entryId: string): Promise<void> => {
    try {
      await tauriIpc.historyRevealDir(entryId);
    } catch (err) {
      const appErr = toAppError(err);
      notify("err", appErr.message);
    }
  };

  if (loading && history.length === 0) {
    return (
      <div className="wire-box history-empty">
        <span style={{ fontSize: 12.5 }}>正在加载历史归档...</span>
      </div>
    );
  }

  if (history.length === 0) {
    return (
      <div className="wire-box history-empty">
        <PixelPet petId={activePetId} pets={pets} state="idle" size={40} />
        <strong style={{ color: "var(--text)", fontSize: 13 }}>暂无已归档记录</strong>
        <div style={{ fontSize: 12 }}>选中句子点击「归档」，开始按天沉淀学习吧</div>
      </div>
    );
  }

  return (
    <>
      {history.map((entry) => {
        const isOpen = expandedId === entry.id;
        return (
          <div key={entry.id} className="wire-box">
            <div className="wire-row">
              <button
                type="button"
                className="wire-title"
                style={{
                  border: "none",
                  background: "transparent",
                  padding: 0,
                  cursor: "pointer",
                  color: "var(--text)",
                  fontFamily: "inherit",
                  textAlign: "left",
                }}
                onClick={() => setExpandedId(isOpen ? null : entry.id)}
              >
                {isOpen ? <ChevronDown size={13.5} /> : <ChevronRight size={13.5} />}
                <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {fileBaseName(entry.filePath)}
                </span>
              </button>
              <div className="btn-group">
                <button
                  type="button"
                  className="icon-sm"
                  title="用默认应用打开文件"
                  onClick={() => void handleOpenFile(entry.id)}
                >
                  <ExternalLink size={12} />
                  <span>打开</span>
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  title="在资源管理器中定位"
                  aria-label="打开所在目录"
                  onClick={() => void handleRevealDir(entry.id)}
                >
                  <FolderOpen size={12} />
                </button>
              </div>
            </div>

            <div className="wire-sub">
              {shortTime(entry.savedAt)} · {entry.actionName}
              {entry.sourceTitle ? ` · ${entry.sourceTitle}` : ""}
            </div>
            <div
              className="wire-sub"
              style={{ color: "var(--text)", opacity: 0.85, marginTop: 4 }}
            >
              「{entry.quotePreview}」
            </div>

            {isOpen && (
              <pre className="history-preview-md sa-scroll selectable">
                {entry.renderedMarkdown}
              </pre>
            )}
          </div>
        );
      })}
    </>
  );
}
