/**
 * @brief Action bar customization, global AI reply style presets, and simplified search site picker.
 */

import { useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  Pencil,
  Plus,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { ActionIcon } from "@/components/ActionIcon";
import { RoundedSelect, type SelectOption } from "@/components/RoundedSelect";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import {
  ALLOWED_ACTION_ICONS,
  toAppError,
  type ActionItem,
  type ActionKind,
  type ReplyStylePreset,
} from "@/types/contract";

interface ActionsSettingsTabProps {
  notify: (kind: "ok" | "err", message: string) => void;
}

const REPLY_STYLE_OPTIONS: readonly { id: ReplyStylePreset; label: string }[] = [
  { id: "concise", label: "通俗简洁" },
  { id: "professional", label: "专业严谨" },
  { id: "analogy", label: "通俗类比" },
  { id: "bullets", label: "分点速读" },
  { id: "custom", label: "自定义" },
];

const SEARCH_PRESETS: readonly { label: string; site: string; template: string }[] = [
  { label: "Google", site: "www.google.com", template: "https://www.google.com/search?q={{query}}" },
  { label: "百度", site: "www.baidu.com", template: "https://www.baidu.com/s?wd={{query}}" },
  { label: "必应", site: "www.bing.com", template: "https://www.bing.com/search?q={{query}}" },
  { label: "知乎", site: "www.zhihu.com", template: "https://www.zhihu.com/search?type=content&q={{query}}" },
  { label: "GitHub", site: "github.com", template: "https://github.com/search?q={{query}}" },
];

const KNOWN_SITE_MAP: Record<string, string> = {
  "www.google.com": "https://www.google.com/search?q={{query}}",
  "google.com": "https://www.google.com/search?q={{query}}",
  "www.baidu.com": "https://www.baidu.com/s?wd={{query}}",
  "baidu.com": "https://www.baidu.com/s?wd={{query}}",
  "www.bing.com": "https://www.bing.com/search?q={{query}}",
  "bing.com": "https://www.bing.com/search?q={{query}}",
  "cn.bing.com": "https://cn.bing.com/search?q={{query}}",
  "www.zhihu.com": "https://www.zhihu.com/search?type=content&q={{query}}",
  "zhihu.com": "https://www.zhihu.com/search?type=content&q={{query}}",
  "github.com": "https://github.com/search?q={{query}}",
  "duckduckgo.com": "https://duckduckgo.com/?q={{query}}",
  "sogou.com": "https://www.sogou.com/web?query={{query}}",
  "www.sogou.com": "https://www.sogou.com/web?query={{query}}",
  "so.com": "https://www.so.com/s?q={{query}}",
  "www.so.com": "https://www.so.com/s?q={{query}}",
};

function extractSearchSiteDisplay(urlTemplate: string | null): string {
  const raw = (urlTemplate ?? "").trim();
  if (!raw) {
    return "www.google.com";
  }
  try {
    const u = new URL(raw.replace("{{query}}", "q"));
    if (KNOWN_SITE_MAP[u.host.toLowerCase()] === raw) {
      return u.host;
    }
    if (raw.includes("{{query}}")) {
      return raw;
    }
    return u.host || raw;
  } catch {
    return raw;
  }
}

function normalizeSearchSiteToTemplate(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) {
    return "";
  }
  if (trimmed.includes("{{query}}")) {
    return /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
  }
  const stripped = trimmed.replace(/^https?:\/\//i, "").replace(/\/+$/, "");
  const host = stripped.split("/")[0]?.toLowerCase() ?? "";
  const matched = KNOWN_SITE_MAP[host];
  if (matched && stripped.toLowerCase() === host) {
    return matched;
  }
  const withScheme = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${stripped}`;
  if (withScheme.includes("?")) {
    return withScheme.endsWith("=") ? `${withScheme}{{query}}` : `${withScheme}&q={{query}}`;
  }
  if (stripped.includes("/")) {
    return `${withScheme}?q={{query}}`;
  }
  return `${withScheme}/search?q={{query}}`;
}

function describeSearchEngine(urlTemplate: string | null): string {
  const raw = (urlTemplate ?? "").trim();
  const preset = SEARCH_PRESETS.find((item) => item.template === raw);
  if (preset) {
    return preset.label;
  }
  return extractSearchSiteDisplay(urlTemplate);
}

function createEmptyAction(order: number): ActionItem {
  const suffix = Math.random().toString(36).slice(2, 7);
  return {
    id: `custom_${Date.now()}_${suffix}`,
    name: "",
    icon: "wand-2",
    kind: "ai",
    builtin: false,
    enabled: true,
    order,
    profileId: null,
    systemPrompt: "",
    userPromptTemplate: "{{text}}",
    urlTemplate: null,
  };
}

function kindLabel(kind: ActionKind): string {
  if (kind === "search") {
    return "网页搜索";
  }
  if (kind === "archive") {
    return "直归档";
  }
  return "AI 动作";
}

/** @brief Settings sub-tab for reply style presets, search site picker, and action bar entries. */
export function ActionsSettingsTab({ notify }: ActionsSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const [editing, setEditing] = useState<ActionItem | null>(null);
  const [searchSiteInput, setSearchSiteInput] = useState("");
  const [isNew, setIsNew] = useState(false);
  const [showAdvancedPrompt, setShowAdvancedPrompt] = useState(false);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const [saving, setSaving] = useState(false);
  const [customStyleDraft, setCustomStyleDraft] = useState(
    config?.customReplyStylePrompt ?? "",
  );

  const sortedActions = useMemo(
    () => (config?.actions ?? []).slice().sort((a, b) => a.order - b.order),
    [config?.actions],
  );
  const profiles = config?.apiProfiles ?? [];
  const defaultProfile =
    profiles.find((p) => p.id === config?.defaultProfileId) ??
    profiles.find((p) => !p.keyDecryptFailed);
  const activeStyle = (config?.replyStyle ?? "concise") as ReplyStylePreset;

  const persistActions = async (next: ActionItem[], okMsg?: string): Promise<boolean> => {
    setSaving(true);
    try {
      const normalized = next.map((item, idx) => ({ ...item, order: idx }));
      await tauriIpc.configSaveActions(normalized);
      if (okMsg) {
        notify("ok", okMsg);
      }
      return true;
    } catch (err) {
      notify("err", toAppError(err).message);
      return false;
    } finally {
      setSaving(false);
    }
  };

  const handleStyleSelect = async (styleId: ReplyStylePreset): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({
        replyStyle: styleId,
        customReplyStylePrompt: customStyleDraft,
      });
      if (styleId !== "custom") {
        notify("ok", "已切换 AI 回复风格");
      }
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleSaveCustomStyle = async (): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({
        replyStyle: "custom",
        customReplyStylePrompt: customStyleDraft,
      });
      notify("ok", "自定义回复风格已保存");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const openEditAction = (action: ActionItem, asNew: boolean): void => {
    setEditing({ ...action });
    setSearchSiteInput(
      action.kind === "search" ? extractSearchSiteDisplay(action.urlTemplate) : "",
    );
    setIsNew(asNew);
    setShowAdvancedPrompt(false);
  };

  const handleToggle = (id: string): void => {
    const next = sortedActions.map((item) =>
      item.id === id ? { ...item, enabled: !item.enabled } : item,
    );
    void persistActions(next);
  };

  const handleMove = (index: number, delta: -1 | 1): void => {
    const target = index + delta;
    if (target < 0 || target >= sortedActions.length) {
      return;
    }
    const next = sortedActions.slice();
    const [moved] = next.splice(index, 1);
    if (!moved) {
      return;
    }
    next.splice(target, 0, moved);
    void persistActions(next);
  };

  const handleSaveEdit = async (): Promise<void> => {
    if (!editing) {
      return;
    }
    const prepared: ActionItem = {
      ...editing,
      name: editing.name.trim(),
      profileId: editing.kind === "ai" ? editing.profileId : null,
      systemPrompt:
        editing.kind === "ai" && editing.systemPrompt?.trim() ? editing.systemPrompt : null,
      userPromptTemplate:
        editing.kind === "ai" ? editing.userPromptTemplate || "{{text}}" : null,
      urlTemplate:
        editing.kind === "search" ? normalizeSearchSiteToTemplate(searchSiteInput) : null,
    };
    const next = isNew
      ? [...sortedActions, prepared]
      : sortedActions.map((item) => (item.id === prepared.id ? prepared : item));
    const ok = await persistActions(next, "动作配置已保存");
    if (ok) {
      setEditing(null);
      setIsNew(false);
    }
  };

  const handleDelete = async (id: string): Promise<void> => {
    const next = sortedActions.filter((item) => item.id !== id);
    const ok = await persistActions(next, "已删除动作");
    if (ok) {
      setConfirmDeleteId(null);
    }
  };

  const handleReset = async (): Promise<void> => {
    try {
      await tauriIpc.configResetDefaults("actions");
      setConfirmReset(false);
      notify("ok", "已恢复默认动作");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  if (editing) {
    const kindOptions: SelectOption[] = [
      { value: "ai", label: "AI 处理动作" },
      { value: "search", label: "网页搜索" },
      { value: "archive", label: "直归档动作" },
    ];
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
      <div className="wire-box field-stack">
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>{isNew ? "新增动作" : "编辑动作"}</strong>
          <button
            type="button"
            className="icon-sm"
            onClick={() => {
              setEditing(null);
              setIsNew(false);
            }}
          >
            返回列表
          </button>
        </div>

        <label className="field-label">
          <span>动作名称</span>
          <input
            className="sa-input selectable"
            placeholder="例如 润色 / 学术搜索"
            value={editing.name}
            onChange={(e) => setEditing({ ...editing, name: e.target.value })}
          />
        </label>

        {!editing.builtin && (
          <div className="field-label">
            <span>动作类型</span>
            <RoundedSelect
              value={editing.kind}
              options={kindOptions}
              onChange={(val) => {
                const kind = val as ActionKind;
                if (kind === "search") {
                  setSearchSiteInput(SEARCH_PRESETS[0]!.site);
                }
                setEditing({
                  ...editing,
                  kind,
                  urlTemplate: kind === "search" ? SEARCH_PRESETS[0]!.template : null,
                  userPromptTemplate: kind === "ai" ? editing.userPromptTemplate || "{{text}}" : null,
                });
              }}
            />
          </div>
        )}

        <div className="field-label">
          <span>图标</span>
          <div className="icon-picker-grid">
            {ALLOWED_ACTION_ICONS.map((iconName) => (
              <button
                key={iconName}
                type="button"
                className={`icon-picker-btn ${editing.icon === iconName ? "selected" : ""}`.trim()}
                title={iconName}
                onClick={() => setEditing({ ...editing, icon: iconName })}
              >
                <ActionIcon name={iconName} size={14} />
              </button>
            ))}
          </div>
        </div>

        {editing.kind === "ai" && (
          <>
            <div className="field-label">
              <span>使用模型</span>
              <RoundedSelect
                value={editing.profileId ?? ""}
                options={modelOptions}
                onChange={(val) => setEditing({ ...editing, profileId: val ? val : null })}
              />
            </div>

            <button
              type="button"
              className="collapse-toggle"
              onClick={() => setShowAdvancedPrompt((v) => !v)}
            >
              <span>高级 Prompt</span>
              {showAdvancedPrompt ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
            </button>

            {showAdvancedPrompt && (
              <div className="field-stack">
                <label className="field-label">
                  <span>System Prompt</span>
                  <textarea
                    rows={2}
                    className="sa-textarea selectable"
                    placeholder="设定动作专属指令..."
                    value={editing.systemPrompt ?? ""}
                    onChange={(e) => setEditing({ ...editing, systemPrompt: e.target.value })}
                  />
                </label>

                <label className="field-label">
                  <span>用户输入模板</span>
                  <textarea
                    rows={2}
                    className="sa-textarea sa-textarea-mono selectable"
                    value={editing.userPromptTemplate ?? ""}
                    onChange={(e) => setEditing({ ...editing, userPromptTemplate: e.target.value })}
                  />
                </label>
              </div>
            )}
          </>
        )}

        {editing.kind === "search" && (
          <div className="field-stack">
            <label className="field-label">
              <span>搜索网站</span>
              <input
                className="sa-input selectable mono-text"
                placeholder="例如 www.baidu.com"
                value={searchSiteInput}
                onChange={(e) => setSearchSiteInput(e.target.value)}
              />
            </label>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
              {SEARCH_PRESETS.map((preset) => (
                <button
                  key={preset.site}
                  type="button"
                  className="icon-sm"
                  style={
                    searchSiteInput.trim().toLowerCase() === preset.site
                      ? { background: "var(--accent)", borderColor: "var(--accent)", color: "#fff" }
                      : undefined
                  }
                  onClick={() => setSearchSiteInput(preset.site)}
                >
                  {preset.label}
                </button>
              ))}
            </div>
          </div>
        )}

        <button
          type="button"
          className="sa-btn sa-btn-primary full-btn"
          disabled={saving}
          onClick={() => void handleSaveEdit()}
        >
          {saving ? "保存中..." : "保存动作"}
        </button>
      </div>
    );
  }

  return (
    <>
      <div className="wire-box field-stack">
        <strong style={{ fontSize: 12.5 }}>AI 回复风格</strong>
        <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
          {REPLY_STYLE_OPTIONS.map((opt) => (
            <button
              key={opt.id}
              type="button"
              className="icon-sm"
              style={
                activeStyle === opt.id
                  ? { background: "var(--accent)", borderColor: "var(--accent)", color: "#fff" }
                  : undefined
              }
              onClick={() => void handleStyleSelect(opt.id)}
            >
              {opt.label}
            </button>
          ))}
        </div>
        {activeStyle === "custom" && (
          <div className="inline-input-row">
            <input
              className="sa-input selectable"
              placeholder="例如：像温和的老师一样讲解，多举例子"
              value={customStyleDraft}
              onChange={(e) => setCustomStyleDraft(e.target.value)}
            />
            <button
              type="button"
              className="sa-btn sa-btn-primary"
              onClick={() => void handleSaveCustomStyle()}
            >
              保存
            </button>
          </div>
        )}
      </div>

      {sortedActions.map((action, idx) => {
        const boundName = action.profileId
          ? profiles.find((p) => p.id === action.profileId)?.name ?? "配置已删"
          : defaultProfile
            ? `默认 · ${defaultProfile.name}`
            : "跟随默认";
        return (
          <div key={action.id} className="wire-box">
            <div className="wire-row">
              <span className="wire-title">
                <ActionIcon name={action.icon} size={14} />
                <span>{action.name}</span>
                {action.builtin && <span className="sa-badge">内置</span>}
              </span>
              <span className="btn-group">
                <button
                  type="button"
                  className="icon-sm"
                  disabled={idx === 0 || saving}
                  aria-label="上移"
                  onClick={() => handleMove(idx, -1)}
                >
                  <ArrowUp size={11.5} />
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  disabled={idx === sortedActions.length - 1 || saving}
                  aria-label="下移"
                  onClick={() => handleMove(idx, 1)}
                >
                  <ArrowDown size={11.5} />
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  aria-label={`编辑 ${action.name}`}
                  onClick={() => openEditAction(action, false)}
                >
                  <Pencil size={11.5} />
                </button>
                {!action.builtin && (
                  <button
                    type="button"
                    className="icon-sm"
                    aria-label={`删除 ${action.name}`}
                    onClick={() => setConfirmDeleteId(action.id)}
                  >
                    <Trash2 size={11.5} />
                  </button>
                )}
                <button
                  type="button"
                  role="switch"
                  aria-checked={action.enabled}
                  aria-label={`启用 ${action.name}`}
                  className={`toggle-switch ${action.enabled ? "on" : ""}`.trim()}
                  onClick={() => handleToggle(action.id)}
                >
                  <span className="toggle-knob" />
                </button>
              </span>
            </div>

            <div className="wire-sub">
              {kindLabel(action.kind)}
              {action.kind === "ai" ? ` · ${boundName}` : ""}
              {action.kind === "search" ? ` · ${describeSearchEngine(action.urlTemplate)}` : ""}
            </div>

            {confirmDeleteId === action.id && (
              <div className="confirm-modal-inline">
                <span>确认删除动作「{action.name}」？</span>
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
                    onClick={() => void handleDelete(action.id)}
                  >
                    确认
                  </button>
                </span>
              </div>
            )}
          </div>
        );
      })}

      <div className="section-foot">
        <button
          type="button"
          className="sa-btn sa-btn-primary"
          onClick={() => openEditAction(createEmptyAction(sortedActions.length), true)}
        >
          <Plus size={13} />
          <span>新增动作</span>
        </button>
        <button type="button" className="sa-btn" onClick={() => setConfirmReset(true)}>
          <RotateCcw size={13} />
          <span>恢复默认</span>
        </button>
      </div>

      {confirmReset && (
        <div className="confirm-modal-inline">
          <span>恢复默认 5 个动作？</span>
          <span className="btn-group">
            <button type="button" className="icon-sm" onClick={() => setConfirmReset(false)}>
              取消
            </button>
            <button
              type="button"
              className="icon-sm icon-sm-danger"
              onClick={() => void handleReset()}
            >
              确认
            </button>
          </span>
        </div>
      )}
    </>
  );
}
