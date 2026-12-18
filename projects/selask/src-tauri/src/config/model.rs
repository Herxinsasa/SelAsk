//! @brief Persistent and IPC-facing configuration data models.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::dpapi::SecretCipher;

/// @brief Minimum API key character length to keep visible prefix and suffix.
pub const MIN_MASKABLE_KEY_LEN: usize = 8;
/// @brief Number of leading characters kept in a masked API key.
pub const MASK_PREFIX_LEN: usize = 3;
/// @brief Number of trailing characters kept in a masked API key.
pub const MASK_SUFFIX_LEN: usize = 4;
/// @brief Replacement placeholder inserted between masked prefix and suffix.
pub const MASK_PLACEHOLDER: &str = "****";

/// @brief Resolved filesystem directories for the current runtime mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePaths {
    pub is_portable: bool,
    pub app_dir: PathBuf,
    pub data_dir: PathBuf,
    pub pets_dir: PathBuf,
    pub webview2_data_dir: PathBuf,
}

/// @brief Application color theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Light,
    White,
    Dark,
}

/// @brief Reasoning / extended-thinking depth preset mapped per LLM protocol.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingDepth {
    #[default]
    Off,
    Auto,
    Low,
    Medium,
    High,
}

fn default_reply_style() -> String {
    "concise".to_string()
}

/// @brief Desktop pet visual animation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetState {
    Idle,
    Thinking,
    Happy,
    Error,
    Sleep,
}

/// @brief Supported upstream LLM wire protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProtocol {
    OpenaiCompat,
    Anthropic,
}

/// @brief Behavior kind of a selection action bar item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Ai,
    Search,
    Archive,
}

/// @brief Identifiers of the six built-in pixel desktop pets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinPetId {
    Octo,
    Ghost,
    Mug,
    Tv,
    Cloud,
    Memo,
}

/// @brief Target scope accepted by `ConfigStore::reset_defaults`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetScope {
    Actions,
    ArchiveTemplate,
}

/// @brief Desktop pet window coordinate in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetPosition {
    pub x: i32,
    pub y: i32,
}

/// @brief On-disk API profile holding only the encrypted secret and cached mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredApiProfile {
    pub id: String,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub encrypted_api_key: Option<String>,
    pub key_mask: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f64>,
    pub timeout_sec: u32,
    pub extra_params_json: Option<String>,
    #[serde(default)]
    pub thinking_depth: ThinkingDepth,
}

impl StoredApiProfile {
    /// @brief Convert a stored profile into a frontend-safe view without exposing plaintext keys.
    pub fn to_view(&self, cipher: &dyn SecretCipher) -> ApiProfileView {
        let (has_api_key, key_decrypt_failed, key_mask) = match self
            .encrypted_api_key
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            None => (false, false, None),
            Some(ciphertext) => match cipher.decrypt(ciphertext) {
                Ok(_) => (true, false, self.key_mask.clone()),
                Err(_) => (true, true, None),
            },
        };

        ApiProfileView {
            id: self.id.clone(),
            name: self.name.clone(),
            protocol: self.protocol,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_api_key,
            key_mask,
            key_decrypt_failed,
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            top_p: self.top_p,
            timeout_sec: self.timeout_sec,
            extra_params_json: self.extra_params_json.clone(),
            thinking_depth: self.thinking_depth,
        }
    }
}

/// @brief Frontend-facing API profile view containing no plaintext secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProfileView {
    pub id: String,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub key_mask: Option<String>,
    pub key_decrypt_failed: bool,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f64>,
    pub timeout_sec: u32,
    pub extra_params_json: Option<String>,
    #[serde(default)]
    pub thinking_depth: ThinkingDepth,
}

/// @brief Payload used to create or update an API profile using three-state `api_key` semantics.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProfileUpsertInput {
    pub id: Option<String>,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f64>,
    pub timeout_sec: u32,
    pub extra_params_json: Option<String>,
    #[serde(default)]
    pub thinking_depth: ThinkingDepth,
}

impl std::fmt::Debug for ApiProfileUpsertInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key_state = match self.api_key.as_deref() {
            None => "keep",
            Some("") => "clear",
            Some(_) => "[REDACTED]",
        };
        f.debug_struct("ApiProfileUpsertInput")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &key_state)
            .field("temperature", &self.temperature)
            .field("max_tokens", &self.max_tokens)
            .field("top_p", &self.top_p)
            .field("timeout_sec", &self.timeout_sec)
            .field("extra_params_json", &self.extra_params_json.is_some())
            .field("thinking_depth", &self.thinking_depth)
            .finish()
    }
}

/// @brief Configured action item displayed in the floating selection action bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub kind: ActionKind,
    pub builtin: bool,
    pub enabled: bool,
    pub order: u32,
    pub profile_id: Option<String>,
    pub system_prompt: Option<String>,
    pub user_prompt_template: Option<String>,
    pub url_template: Option<String>,
}

/// @brief Local Markdown archiving settings and templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveConfig {
    pub root_dir: String,
    pub filename_template: String,
    pub content_template: String,
    pub annotation_profile_id: Option<String>,
    pub annotation_prompt: String,
}

/// @brief Partial update payload for general application settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralConfigPatch {
    pub theme: Option<ThemeMode>,
    pub active_pet_id: Option<String>,
    pub default_profile_id: Option<String>,
    pub selection_paused: Option<bool>,
    pub blacklist: Option<Vec<String>>,
    pub archive: Option<ArchiveConfig>,
    pub reply_style: Option<String>,
    pub custom_reply_style_prompt: Option<String>,
}

/// @brief On-disk root configuration document persisted to `config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAppConfig {
    pub version: u32,
    pub theme: ThemeMode,
    pub active_pet_id: String,
    #[serde(default)]
    pub default_profile_id: Option<String>,
    pub pet_position: Option<PetPosition>,
    pub selection_paused: bool,
    pub blacklist: Vec<String>,
    pub api_profiles: Vec<StoredApiProfile>,
    pub actions: Vec<ActionItem>,
    pub archive: ArchiveConfig,
    #[serde(default = "default_reply_style")]
    pub reply_style: String,
    #[serde(default)]
    pub custom_reply_style_prompt: String,
}

/// @brief Frontend-facing root configuration snapshot enriched with runtime flags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfigView {
    pub version: u32,
    pub is_portable: bool,
    pub app_dir: String,
    pub data_dir: String,
    pub theme: ThemeMode,
    pub active_pet_id: String,
    #[serde(default)]
    pub default_profile_id: Option<String>,
    pub pet_position: Option<PetPosition>,
    pub selection_paused: bool,
    pub autostart_enabled: bool,
    pub blacklist: Vec<String>,
    pub api_profiles: Vec<ApiProfileView>,
    pub actions: Vec<ActionItem>,
    pub archive: ArchiveConfig,
    #[serde(default = "default_reply_style")]
    pub reply_style: String,
    #[serde(default)]
    pub custom_reply_style_prompt: String,
}

/// @brief Mask a plaintext API key by keeping a short prefix and suffix, hiding short keys fully.
pub fn mask_api_key(plain: &str) -> String {
    let chars: Vec<char> = plain.chars().collect();
    if chars.len() < MIN_MASKABLE_KEY_LEN {
        return MASK_PLACEHOLDER.to_string();
    }
    let prefix: String = chars[..MASK_PREFIX_LEN].iter().collect();
    let suffix: String = chars[chars.len() - MASK_SUFFIX_LEN..].iter().collect();
    format!("{prefix}{MASK_PLACEHOLDER}{suffix}")
}
