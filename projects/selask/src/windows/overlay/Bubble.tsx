/**
 * @brief Single-instance interaction bubble supporting streaming AI Q&A and archive reflection.
 */

import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  AlertTriangle,
  Check,
  Copy,
  RotateCw,
  Save,
  Settings,
  X,
} from "lucide-react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { ActionIcon } from "@/components/ActionIcon";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { useOverlayStore } from "@/stores/overlayStore";

const QUOTE_COLLAPSE_CHARS = 120;

function formatTodayDate(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function formatDisplayTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function MarkdownView({ content }: { content: string }) {
  return (
    <div className="md-content">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children }) => (
            <a
              href={href}
              onClick={(e) => {
                e.preventDefault();
                if (href && /^https?:\/\//i.test(href)) {
                  void openUrl(href);
                }
              }}
            >
              {children}
            </a>
          ),
        }}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
}

/** @brief Reusable floating bubble card matching the approved prototype layout and tokens. */
export function Bubble() {
  const archiveCfg = useAppStore((s) => s.config?.archive);
  const bubbleMode = useOverlayStore((s) => s.bubbleMode);
  const selection = useOverlayStore((s) => s.selection);
  const activeAction = useOverlayStore((s) => s.activeAction);
  const actionTitle = useOverlayStore((s) => s.actionTitle);
  const activeProfileId = useOverlayStore((s) => s.activeProfileId);
  const activeProfileName = useOverlayStore((s) => s.activeProfileName);
  const messages = useOverlayStore((s) => s.messages);
  const isStreaming = useOverlayStore((s) => s.isStreaming);
  const error = useOverlayStore((s) => s.error);
  const degradedNotice = useOverlayStore((s) => s.degradedNotice);
  const reflection = useOverlayStore((s) => s.reflection);
  const savingArchive = useOverlayStore((s) => s.savingArchive);
  const archiveError = useOverlayStore((s) => s.archiveError);
  const unsavedGuardOpen = useOverlayStore((s) => s.unsavedGuardOpen);

  const setInteractive = useOverlayStore((s) => s.setInteractive);
  const setReflection = useOverlayStore((s) => s.setReflection);
  const enterArchiveFromBubble = useOverlayStore((s) => s.enterArchiveFromBubble);
  const sendFollowUp = useOverlayStore((s) => s.sendFollowUp);
  const stopStreaming = useOverlayStore((s) => s.stopStreaming);
  const retryLastRequest = useOverlayStore((s) => s.retryLastRequest);
  const saveArchive = useOverlayStore((s) => s.saveArchive);
  const discardAndContinue = useOverlayStore((s) => s.discardAndContinue);
  const dismissUnsavedGuard = useOverlayStore((s) => s.dismissUnsavedGuard);
  const handleRequestClose = useOverlayStore((s) => s.handleRequestClose);
  const copyText = useOverlayStore((s) => s.copyText);

  const [followUpText, setFollowUpText] = useState("");
  const [quoteExpanded, setQuoteExpanded] = useState(false);
  const [copied, setCopied] = useState(false);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const targetFileName = useMemo(() => {
    const tpl = archiveCfg?.filenameTemplate ?? "{{date}}.md";
    return tpl.replace("{{date}}", formatTodayDate());
  }, [archiveCfg?.filenameTemplate]);

  const primaryReply = messages[1]?.role === "assistant" ? messages[1].content : "";
  const followUpMessages = messages.slice(2);

  useEffect(() => {
    setQuoteExpanded(false);
    setFollowUpText("");
  }, [selection?.selectionId]);

  useEffect(() => {
    if (bubbleMode !== "archive") {
      return;
    }
    inputRef.current?.focus();
    const timer = window.setTimeout(() => inputRef.current?.focus(), 45);
    return () => window.clearTimeout(timer);
  }, [bubbleMode]);

  useEffect(() => {
    const el = bodyRef.current;
    if (el && isStreaming) {
      el.scrollTop = el.scrollHeight;
    }
  }, [messages, isStreaming]);

  const handleCopyReply = async (): Promise<void> => {
    const parts: string[] = [];
    if (primaryReply) {
      parts.push(primaryReply);
    }
    for (const msg of followUpMessages) {
      if (msg.content.trim()) {
        parts.push(msg.role === "user" ? `追问：${msg.content}` : msg.content);
      }
    }
    const text = parts.join("\n\n") || selection?.text || "";
    if (!text) {
      return;
    }
    const ok = await copyText(text);
    if (ok) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    }
  };

  const handleSubmit = (): void => {
    if (bubbleMode === "archive") {
      void saveArchive();
      return;
    }
    if (isStreaming) {
      void stopStreaming();
      return;
    }
    const trimmed = followUpText.trim();
    if (!trimmed) {
      return;
    }
    setFollowUpText("");
    void sendFollowUp(trimmed);
  };

  const handleInputKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) {
      return;
    }
    if (bubbleMode === "archive") {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        void saveArchive();
      }
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      handleSubmit();
    }
  };

  const openSettingsForError = (): void => {
    const subTab = error?.code === "PROFILE_NOT_FOUND" ? "actions" : "api";
    void tauriIpc.drawerOpen("settings", subTab);
  };

  const quoteRaw = selection?.text ?? "";
  const isLongQuote = quoteRaw.length > QUOTE_COLLAPSE_CHARS;
  const quoteDisplay =
    isLongQuote && !quoteExpanded ? `${quoteRaw.slice(0, QUOTE_COLLAPSE_CHARS)}…` : quoteRaw;

  const headerLabel = (() => {
    if (error && bubbleMode === "ai") {
      return `${actionTitle || "AI"} · 请求异常`;
    }
    if (bubbleMode === "archive") {
      return `归档预览 · 将追加至 ${targetFileName}`;
    }
    if (isStreaming) {
      return `${actionTitle || "AI"} · 正在流式生成...`;
    }
    return activeProfileName ? `${actionTitle || "AI"} · ${activeProfileName}` : actionTitle || "AI";
  })();

  const sourceLabel = [selection?.sourceApp, selection?.windowTitle]
    .filter((v) => v && v.trim().length > 0)
    .join(" - ");

  return (
    <div className="bubble-card" role="dialog" aria-label={headerLabel}>
      <div className="bubble-head">
        <span className="bubble-head-title">
          {error && bubbleMode === "ai" ? (
            <AlertTriangle size={14} strokeWidth={1.85} className="text-err" />
          ) : bubbleMode === "archive" ? (
            <Save size={14} strokeWidth={1.85} />
          ) : (
            <ActionIcon name={activeAction?.icon ?? "sparkles"} size={14} />
          )}
          <span className="bubble-head-text">{headerLabel}</span>
        </span>
        <div className="bubble-head-actions">
          <button type="button" className="icon-sm" onClick={() => void handleCopyReply()}>
            {copied ? <Check size={13} strokeWidth={2} /> : <Copy size={13} strokeWidth={1.8} />}
            <span>{copied ? "已复制" : "复制"}</span>
          </button>
          {bubbleMode === "ai" && (
            <button type="button" className="icon-sm" onClick={enterArchiveFromBubble}>
              <Save size={13} strokeWidth={1.8} />
              <span>归档</span>
            </button>
          )}
          <button
            type="button"
            className="icon-sm icon-sm-square"
            title="关闭"
            aria-label="关闭气泡"
            onClick={() => void handleRequestClose("escape")}
          >
            <X size={13} strokeWidth={1.9} />
          </button>
        </div>
      </div>

      <div ref={bodyRef} className="bubble-body sa-scroll selectable">
        {bubbleMode === "archive" ? (
          <>
            <div
              className={`quote-collapse ${isLongQuote ? "is-clickable" : ""}`.trim()}
              onClick={() => {
                if (isLongQuote) {
                  setQuoteExpanded((v) => !v);
                }
              }}
            >
              {sourceLabel && <div>来源：{sourceLabel}</div>}
              {selection?.capturedAt && <div>时间：{formatDisplayTime(selection.capturedAt)}</div>}
              <div className="quote-text-line">原文：{quoteDisplay}</div>
            </div>

            {degradedNotice && (
              <div className="degraded-box">
                <AlertTriangle size={14} strokeWidth={1.8} />
                <span>{degradedNotice}</span>
              </div>
            )}

            {(primaryReply || isStreaming) && (
              <div className="archive-note-box">
                <div className="archive-note-title">
                  {activeAction?.kind === "archive" ? "AI 自动注解" : "AI 回复快照"}
                </div>
                {primaryReply ? (
                  <MarkdownView content={primaryReply} />
                ) : (
                  <span className="muted-text">
                    正在生成自动注解中 <span className="stream-cursor" />
                  </span>
                )}
              </div>
            )}

            {archiveError && (
              <div className="error-box" style={{ marginTop: 10 }}>
                <strong>归档失败（{archiveError.code}）：</strong>
                {archiveError.message}
              </div>
            )}
          </>
        ) : (
          <>
            <div
              className={`quote-collapse ${isLongQuote ? "is-clickable" : ""}`.trim()}
              onClick={() => {
                if (isLongQuote) {
                  setQuoteExpanded((v) => !v);
                }
              }}
            >
              原文：{quoteDisplay}
            </div>

            {messages.length >= 2 && (
              <div className="bubble-answer">
                {primaryReply ? (
                  <MarkdownView content={primaryReply} />
                ) : isStreaming ? (
                  <span className="muted-text">
                    正在流式生成解析中 <span className="stream-cursor" />
                  </span>
                ) : null}
                {primaryReply && isStreaming && followUpMessages.length === 0 && (
                  <span className="stream-cursor" />
                )}
              </div>
            )}

            {followUpMessages.map((msg, idx) => {
              const isLast = idx === followUpMessages.length - 1;
              if (msg.role === "user") {
                return (
                  <div key={`fu-${idx}`} className="qa-turn">
                    <div className="qa-user">追问：{msg.content}</div>
                  </div>
                );
              }
              return (
                <div key={`fa-${idx}`} className="qa-answer">
                  {msg.content ? (
                    <MarkdownView content={msg.content} />
                  ) : isStreaming && isLast ? (
                    <span className="muted-text">
                      思考中 <span className="stream-cursor" />
                    </span>
                  ) : null}
                  {msg.content && isStreaming && isLast && <span className="stream-cursor" />}
                </div>
              );
            })}

            {error && (
              <div className="error-box" style={{ marginTop: messages.length >= 2 ? 12 : 0 }}>
                <div>
                  <strong>调用失败（{error.code}）：</strong>
                  {error.message}
                </div>
                <div className="error-actions">
                  {activeProfileId !== null && (
                    <button
                      type="button"
                      className="icon-sm"
                      onClick={() => void retryLastRequest()}
                    >
                      <RotateCw size={13} strokeWidth={1.8} />
                      <span>重试</span>
                    </button>
                  )}
                  <button type="button" className="icon-sm" onClick={openSettingsForError}>
                    <Settings size={13} strokeWidth={1.8} />
                    <span>
                      {error.code === "PROFILE_NOT_FOUND" ? "去设置绑定模型" : "去设置检查 Key"}
                    </span>
                  </button>
                </div>
              </div>
            )}
          </>
        )}
      </div>

      {unsavedGuardOpen && (
        <div className="unsaved-banner" role="alert">
          <span className="unsaved-text">
            <AlertTriangle size={14} strokeWidth={1.85} />
            <span>你已输入「个人感悟」尚未保存，确定关闭吗？</span>
          </span>
          <span className="unsaved-actions">
            <button
              type="button"
              className="icon-sm"
              disabled={savingArchive}
              onClick={() => void saveArchive()}
            >
              保存并关闭
            </button>
            <button
              type="button"
              className="icon-sm"
              disabled={savingArchive}
              onClick={() => dismissUnsavedGuard()}
            >
              继续编辑
            </button>
            <button
              type="button"
              className="icon-sm"
              disabled={savingArchive}
              onClick={() => void discardAndContinue()}
            >
              直接放弃
            </button>
          </span>
        </div>
      )}

      <div className="bubble-foot">
        <input
          ref={inputRef}
          type="text"
          className="sa-input selectable"
          value={bubbleMode === "archive" ? reflection : followUpText}
          onMouseDown={() => setInteractive(true)}
          onFocus={() => setInteractive(true)}
          onChange={(e) => {
            if (bubbleMode === "archive") {
              setReflection(e.target.value);
            } else {
              setFollowUpText(e.target.value);
            }
          }}
          onKeyDown={handleInputKeyDown}
          placeholder={
            bubbleMode === "archive"
              ? "补充你的个人感悟（可留空，Ctrl+Enter 保存）..."
              : isStreaming
                ? "生成中，可点击右侧停止..."
                : error
                  ? "请先重试或修改配置..."
                  : "继续追问（Enter 发送，上下文自动延续）..."
          }
        />
        <button
          type="button"
          className="sa-btn sa-btn-primary bubble-submit"
          disabled={bubbleMode === "archive" && savingArchive}
          onClick={handleSubmit}
        >
          {bubbleMode === "archive"
            ? savingArchive
              ? "保存中..."
              : "保存归档"
            : isStreaming
              ? "停止"
              : "发送"}
        </button>
      </div>
    </div>
  );
}
