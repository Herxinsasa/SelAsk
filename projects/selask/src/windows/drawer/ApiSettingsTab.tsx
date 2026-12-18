/**
 * @brief Multi-profile API protocol management (OpenAI-compatible & Anthropic native).
 */

import { useState } from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Zap,
} from "lucide-react";
import { RoundedSelect, type SelectOption } from "@/components/RoundedSelect";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import {
  toAppError,
  type ApiProfileUpsertInput,
  type ApiProfileView,
  type LlmProtocol,
  type ThinkingDepth,
} from "@/types/contract";

interface ApiSettingsTabProps {
  notify: (kind: "ok" | "err", message: string) => void;
}

interface DraftForm {
  id: string | null;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;
  model: string;
  apiKeyInput: string;
  clearExistingKey: boolean;
  hasExistingKey: boolean;
  thinkingDepth: ThinkingDepth;
  temperature: string;
  maxTokens: string;
  topP: string;
  timeoutSec: string;
  extraParamsJson: string;
}

const THINKING_DEPTH_OPTIONS: readonly SelectOption[] = [
  { value: "off", label: "关闭" },
  { value: "auto", label: "自动" },
  { value: "low", label: "轻度" },
  { value: "medium", label: "中度" },
  { value: "high", label: "深度" },
];

const THINKING_DEPTH_LABELS: Record<ThinkingDepth, string> = {
  off: "不思考",
  auto: "自动思考",
  low: "轻度思考",
  medium: "中度思考",
  high: "深度推理",
};

function emptyDraft(): DraftForm {
  return {
    id: null,
    name: "",
    protocol: "openai_compat",
    baseUrl: "https://api.openai.com/v1",
    model: "",
    apiKeyInput: "",
    clearExistingKey: false,
    hasExistingKey: false,
    thinkingDepth: "off",
    temperature: "",
    maxTokens: "",
    topP: "",
    timeoutSec: "60",
    extraParamsJson: "",
  };
}

function draftFromProfile(profile: ApiProfileView): DraftForm {
  return {
    id: profile.id,
    name: profile.name,
    protocol: profile.protocol,
    baseUrl: profile.baseUrl,
    model: profile.model,
    apiKeyInput: "",
    clearExistingKey: false,
    hasExistingKey: profile.hasApiKey,
    thinkingDepth: profile.thinkingDepth ?? "off",
    temperature: profile.temperature === null ? "" : String(profile.temperature),
    maxTokens: profile.maxTokens === null ? "" : String(profile.maxTokens),
    topP: profile.topP === null ? "" : String(profile.topP),
    timeoutSec: String(profile.timeoutSec),
    extraParamsJson: profile.extraParamsJson ?? "",
  };
}

function parseOptionalNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : Number.NaN;
}

function toUpsertInput(form: DraftForm): ApiProfileUpsertInput | string {
  const temperature = parseOptionalNumber(form.temperature);
  const maxTokens = parseOptionalNumber(form.maxTokens);
  const topP = parseOptionalNumber(form.topP);
  const timeoutSec = Number(form.timeoutSec.trim() || "60");
  if (
    Number.isNaN(temperature ?? 0) ||
    Number.isNaN(maxTokens ?? 0) ||
    Number.isNaN(topP ?? 0) ||
    !Number.isFinite(timeoutSec)
  ) {
    return "高级参数中的数值字段格式不正确";
  }

  let apiKey: string | null = null;
  if (form.id === null) {
    apiKey = form.apiKeyInput.length > 0 ? form.apiKeyInput : null;
  } else if (form.clearExistingKey) {
    apiKey = "";
  } else if (form.apiKeyInput.length > 0) {
    apiKey = form.apiKeyInput;
  } else {
    apiKey = null;
  }

  return {
    id: form.id,
    name: form.name,
    protocol: form.protocol,
    baseUrl: form.baseUrl,
    model: form.model,
    apiKey,
    temperature,
    maxTokens: maxTokens === null ? null : Math.round(maxTokens),
    topP,
    timeoutSec: Math.round(timeoutSec),
    extraParamsJson: form.extraParamsJson.trim() ? form.extraParamsJson : null,
    thinkingDepth: form.thinkingDepth,
  };
}

function shortHost(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** @brief Settings sub-tab for multi-profile API configuration, default switching, and model fetch. */
export function ApiSettingsTab({ notify }: ApiSettingsTabProps) {
  const config = useAppStore((s) => s.config);
  const profiles = config?.apiProfiles ?? [];
  const defaultProfileId =
    config?.defaultProfileId ?? profiles.find((p) => !p.keyDecryptFailed)?.id ?? null;

  const [editing, setEditing] = useState<DraftForm | null>(null);
  const [fetchedModels, setFetchedModels] = useState<string[]>([]);
  const [manualModelInput, setManualModelInput] = useState(false);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [testingKey, setTestingKey] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const openEditor = (draft: DraftForm): void => {
    setEditing(draft);
    setFetchedModels([]);
    setManualModelInput(false);
    setShowAdvanced(false);
  };

  const handleSetDefault = async (profile: ApiProfileView): Promise<void> => {
    try {
      await tauriIpc.configUpdateGeneral({ defaultProfileId: profile.id });
      notify("ok", `已切换默认模型为「${profile.name}」`);
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  const handleFetchModels = async (): Promise<void> => {
    if (!editing || fetchingModels) {
      return;
    }
    const payload = toUpsertInput(editing);
    if (typeof payload === "string") {
      notify("err", payload);
      return;
    }
    setFetchingModels(true);
    try {
      const models = await tauriIpc.llmFetchModels({ profileId: null, draft: payload });
      setFetchedModels(models);
      setManualModelInput(false);
      setEditing((prev) => {
        if (!prev) {
          return prev;
        }
        if (models.length > 0 && !models.includes(prev.model.trim())) {
          return { ...prev, model: models[0] ?? "" };
        }
        return prev;
      });
      notify("ok", `已获取 ${models.length} 个可用模型`);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setFetchingModels(false);
    }
  };

  const handleTestSaved = async (profile: ApiProfileView): Promise<void> => {
    setTestingKey(profile.id);
    try {
      const res = await tauriIpc.llmTestConnection({ profileId: profile.id, draft: null });
      notify("ok", `${profile.name} 连通性通过 (${res.latencyMs}ms)`);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setTestingKey(null);
    }
  };

  const handleTestDraft = async (): Promise<void> => {
    if (!editing) {
      return;
    }
    const payload = toUpsertInput(editing);
    if (typeof payload === "string") {
      notify("err", payload);
      return;
    }
    setTestingKey("draft");
    try {
      const res = await tauriIpc.llmTestConnection({ profileId: null, draft: payload });
      notify("ok", `连通性通过 (${res.latencyMs}ms)`);
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setTestingKey(null);
    }
  };

  const handleSave = async (): Promise<void> => {
    if (!editing || saving) {
      return;
    }
    const payload = toUpsertInput(editing);
    if (typeof payload === "string") {
      notify("err", payload);
      return;
    }
    setSaving(true);
    try {
      await tauriIpc.configSaveApiProfile(payload);
      setEditing(null);
      notify("ok", "API 配置已使用 DPAPI 加密保存");
    } catch (err) {
      notify("err", toAppError(err).message);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (profileId: string): Promise<void> => {
    try {
      await tauriIpc.configDeleteApiProfile(profileId);
      setConfirmDeleteId(null);
      notify("ok", "已删除 API 配置");
    } catch (err) {
      notify("err", toAppError(err).message);
    }
  };

  if (editing) {
    const showDropdown = fetchedModels.length > 0 && !manualModelInput;
    const modelOptions: SelectOption[] = fetchedModels.map((id) => ({ value: id, label: id }));
    return (
      <div className="wire-box field-stack">
        <div className="wire-row">
          <strong style={{ fontSize: 12.5 }}>
            {editing.id ? "编辑 API 配置" : "新增 API 接口"}
          </strong>
          <button type="button" className="icon-sm" onClick={() => setEditing(null)}>
            返回列表
          </button>
        </div>

        <label className="field-label">
          <span>显示名称</span>
          <input
            className="sa-input selectable"
            placeholder="例如 DeepSeek / Claude"
            value={editing.name}
            onChange={(e) => setEditing((prev) => (prev ? { ...prev, name: e.target.value } : prev))}
          />
        </label>

        <div className="field-label">
          <span>协议类型</span>
          <div className="theme-seg" style={{ width: "100%", display: "grid", gridTemplateColumns: "1fr 1fr" }}>
            <button
              type="button"
              className={`theme-seg-btn ${editing.protocol === "openai_compat" ? "active" : ""}`.trim()}
              style={{ justifyContent: "center" }}
              onClick={() => {
                setFetchedModels([]);
                setEditing((prev) =>
                  prev
                    ? {
                        ...prev,
                        protocol: "openai_compat",
                        baseUrl:
                          prev.id === null && prev.baseUrl === "https://api.anthropic.com"
                            ? "https://api.openai.com/v1"
                            : prev.baseUrl,
                      }
                    : prev,
                );
              }}
            >
              OpenAI 兼容
            </button>
            <button
              type="button"
              className={`theme-seg-btn ${editing.protocol === "anthropic" ? "active" : ""}`.trim()}
              style={{ justifyContent: "center" }}
              onClick={() => {
                setFetchedModels([]);
                setEditing((prev) =>
                  prev
                    ? {
                        ...prev,
                        protocol: "anthropic",
                        baseUrl:
                          prev.id === null && prev.baseUrl === "https://api.openai.com/v1"
                            ? "https://api.anthropic.com"
                            : prev.baseUrl,
                      }
                    : prev,
                );
              }}
            >
              Anthropic 原生
            </button>
          </div>
        </div>

        <label className="field-label">
          <span>API 地址</span>
          <input
            className="sa-input selectable mono-text"
            placeholder="https://api.openai.com/v1"
            value={editing.baseUrl}
            onChange={(e) =>
              setEditing((prev) => (prev ? { ...prev, baseUrl: e.target.value } : prev))
            }
          />
        </label>

        <label className="field-label">
          <span>API Key</span>
          <input
            type="password"
            className="sa-input selectable mono-text"
            disabled={editing.clearExistingKey}
            placeholder={
              editing.id && editing.hasExistingKey ? "留空则保留已加密密钥" : "可留空（本地模型）"
            }
            value={editing.apiKeyInput}
            onChange={(e) =>
              setEditing((prev) => (prev ? { ...prev, apiKeyInput: e.target.value } : prev))
            }
          />
        </label>

        {editing.id && editing.hasExistingKey && (
          <label
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6,
              fontSize: 11.5,
              color: "var(--muted)",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={editing.clearExistingKey}
              onChange={(e) => {
                const checked = e.target.checked;
                setEditing((prev) =>
                  prev
                    ? {
                        ...prev,
                        clearExistingKey: checked,
                        apiKeyInput: checked ? "" : prev.apiKeyInput,
                      }
                    : prev,
                );
              }}
            />
            <span>保存时显式清空已存密钥</span>
          </label>
        )}

        <div className="field-label">
          <div className="wire-row">
            <span>模型</span>
            {fetchedModels.length > 0 && (
              <button
                type="button"
                className="icon-sm"
                style={{ padding: "1px 6px", fontSize: 11 }}
                onClick={() => setManualModelInput((v) => !v)}
              >
                {manualModelInput ? "下拉选择" : "手动输入"}
              </button>
            )}
          </div>
          <div className="inline-input-row">
            {showDropdown ? (
              <div style={{ flex: 1, minWidth: 0 }}>
                <RoundedSelect
                  value={editing.model}
                  options={modelOptions}
                  placeholder="请选择模型..."
                  mono
                  onChange={(model) => setEditing((prev) => (prev ? { ...prev, model } : prev))}
                />
              </div>
            ) : (
              <input
                className="sa-input selectable mono-text"
                placeholder="填写地址与 Key 后点击右侧获取"
                value={editing.model}
                onChange={(e) =>
                  setEditing((prev) => (prev ? { ...prev, model: e.target.value } : prev))
                }
              />
            )}
            <button
              type="button"
              className="sa-btn"
              disabled={fetchingModels}
              onClick={() => void handleFetchModels()}
            >
              <RefreshCw size={12.5} />
              <span>{fetchingModels ? "获取中" : "获取模型"}</span>
            </button>
          </div>
        </div>

        <div className="field-label">
          <span>思考深度</span>
          <RoundedSelect
            value={editing.thinkingDepth}
            options={THINKING_DEPTH_OPTIONS}
            onChange={(val) =>
              setEditing((prev) => (prev ? { ...prev, thinkingDepth: val as ThinkingDepth } : prev))
            }
          />
        </div>

        <button
          type="button"
          className="collapse-toggle"
          onClick={() => setShowAdvanced((v) => !v)}
        >
          <span>高级参数</span>
          {showAdvanced ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
        </button>

        {showAdvanced && (
          <div className="field-stack">
            <div className="field-grid-3">
              <label className="field-label">
                <span>Temperature</span>
                <input
                  className="sa-input selectable mono-text"
                  placeholder="默认"
                  value={editing.temperature}
                  onChange={(e) =>
                    setEditing((prev) => (prev ? { ...prev, temperature: e.target.value } : prev))
                  }
                />
              </label>
              <label className="field-label">
                <span>Max Tokens</span>
                <input
                  className="sa-input selectable mono-text"
                  placeholder="默认"
                  value={editing.maxTokens}
                  onChange={(e) =>
                    setEditing((prev) => (prev ? { ...prev, maxTokens: e.target.value } : prev))
                  }
                />
              </label>
              <label className="field-label">
                <span>Top P</span>
                <input
                  className="sa-input selectable mono-text"
                  placeholder="默认"
                  value={editing.topP}
                  onChange={(e) =>
                    setEditing((prev) => (prev ? { ...prev, topP: e.target.value } : prev))
                  }
                />
              </label>
            </div>

            <label className="field-label">
              <span>超时时间</span>
              <input
                className="sa-input selectable mono-text"
                value={editing.timeoutSec}
                onChange={(e) =>
                  setEditing((prev) => (prev ? { ...prev, timeoutSec: e.target.value } : prev))
                }
              />
            </label>

            <label className="field-label">
              <span>额外 JSON 参数</span>
              <textarea
                rows={2}
                className="sa-textarea sa-textarea-mono selectable"
                placeholder='{"seed": 42}'
                value={editing.extraParamsJson}
                onChange={(e) =>
                  setEditing((prev) =>
                    prev ? { ...prev, extraParamsJson: e.target.value } : prev,
                  )
                }
              />
            </label>
          </div>
        )}

        <div className="section-foot" style={{ marginTop: 4 }}>
          <button
            type="button"
            className="sa-btn"
            disabled={testingKey !== null}
            onClick={() => void handleTestDraft()}
          >
            <Zap size={13} />
            <span>{testingKey === "draft" ? "测试中..." : "测试连接"}</span>
          </button>
          <button
            type="button"
            className="sa-btn sa-btn-primary"
            disabled={saving}
            onClick={() => void handleSave()}
          >
            {saving ? "保存中..." : "保存配置"}
          </button>
        </div>
      </div>
    );
  }

  return (
    <>
      {profiles.length === 0 && (
        <div
          className="wire-box"
          style={{ textAlign: "center", padding: "24px 12px", color: "var(--muted)", fontSize: 12 }}
        >
          尚未配置任何 AI API。点击下方按钮添加，可自动获取可用模型。
        </div>
      )}

      {profiles.map((profile) => {
        const isDefault = profile.id === defaultProfileId;
        return (
          <div key={profile.id} className="wire-box">
            <div className="wire-row">
              <span className="wire-title">
                <strong style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {profile.name}
                </strong>
                {isDefault && (
                  <span className="sa-badge" style={{ display: "inline-flex", alignItems: "center", gap: 3 }}>
                    <Check size={10.5} />
                    <span>默认</span>
                  </span>
                )}
              </span>
              <span className="btn-group">
                {!isDefault && !profile.keyDecryptFailed && (
                  <button
                    type="button"
                    className="icon-sm"
                    onClick={() => void handleSetDefault(profile)}
                  >
                    设为默认
                  </button>
                )}
                <button
                  type="button"
                  className="icon-sm"
                  disabled={testingKey !== null}
                  onClick={() => void handleTestSaved(profile)}
                >
                  {testingKey === profile.id ? "测速中" : "测速"}
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  title="编辑"
                  aria-label={`编辑 ${profile.name}`}
                  onClick={() => openEditor(draftFromProfile(profile))}
                >
                  <Pencil size={12} />
                </button>
                <button
                  type="button"
                  className="icon-sm"
                  title="删除"
                  aria-label={`删除 ${profile.name}`}
                  onClick={() => setConfirmDeleteId(profile.id)}
                >
                  <Trash2 size={12} />
                </button>
              </span>
            </div>

            <div className="wire-sub">
              {profile.protocol === "anthropic" ? "Anthropic 原生" : "OpenAI 兼容"} ·{" "}
              {shortHost(profile.baseUrl)} · <span className="mono-text">{profile.model}</span>
            </div>

            <div style={{ marginTop: 6, display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
              {profile.keyDecryptFailed ? (
                <span className="sa-badge badge-warn" style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
                  <AlertTriangle size={11} />
                  <span>密钥无法解密</span>
                </span>
              ) : profile.hasApiKey ? (
                <span className="sa-badge badge-ok">DPAPI 已加密 {profile.keyMask ?? ""}</span>
              ) : (
                <span className="sa-badge">无密钥</span>
              )}
              <span className="sa-badge">
                {THINKING_DEPTH_LABELS[profile.thinkingDepth ?? "off"]}
              </span>
            </div>

            {confirmDeleteId === profile.id && (
              <div className="confirm-modal-inline">
                <span>确认删除「{profile.name}」？</span>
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
                    onClick={() => void handleDelete(profile.id)}
                  >
                    确认
                  </button>
                </span>
              </div>
            )}
          </div>
        );
      })}

      <button
        type="button"
        className="sa-btn sa-btn-primary full-btn"
        onClick={() => openEditor(emptyDraft())}
      >
        <Plus size={14} />
        <span>新增 API 接口</span>
      </button>
    </>
  );
}
