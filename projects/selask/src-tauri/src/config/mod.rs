//! @brief Configuration path resolution, atomic persistence, validation, and management.

pub mod defaults;
pub mod dpapi;
pub mod model;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::config::defaults::{DEFAULT_ANNOTATION_PROMPT, SEARCH_QUERY_PLACEHOLDER};
use crate::error::{AppError, ErrorCode};
use crate::llm::types::ResolvedLlmProfile;

pub use defaults::{
    default_actions, default_archive_config, default_config, ALLOWED_ACTION_ICONS, CONFIG_VERSION,
    DEFAULT_ACTIVE_PET_ID, DEFAULT_ARCHIVE_CONTENT_TEMPLATE, DEFAULT_ARCHIVE_FILENAME_TEMPLATE,
    DEFAULT_REPLY_STYLE, DEFAULT_SEARCH_URL_TEMPLATE, DEFAULT_TIMEOUT_SEC,
    DEFAULT_TRANSLATE_PROMPT, LEGACY_DEFAULT_TRANSLATE_PROMPT, MAX_TIMEOUT_SEC, MIN_TIMEOUT_SEC,
};
pub use dpapi::{SecretCipher, WindowsDpapiCipher};
pub use model::{
    mask_api_key, ActionItem, ActionKind, ApiProfileUpsertInput, ApiProfileView, AppConfigView,
    ArchiveConfig, BuiltinPetId, GeneralConfigPatch, LlmProtocol, PetPosition, PetState,
    ResetScope, RuntimePaths, StoredApiProfile, StoredAppConfig, ThemeMode, ThinkingDepth,
};

/// @brief Marker filename beside the executable that activates portable mode.
pub const PORTABLE_MARKER_FILE: &str = "portable";
/// @brief Application directory name under `%APPDATA%` in standard installed mode.
pub const APP_DIR_NAME: &str = "SelAsk";
/// @brief Subdirectory name inside `exe_dir` used in portable mode.
pub const PORTABLE_DATA_DIR_NAME: &str = "data";
/// @brief Subdirectory name inside `data_dir` storing custom pet packs.
pub const PETS_DIR_NAME: &str = "pets";
/// @brief Subdirectory name inside `data_dir` storing WebView2 user data.
pub const WEBVIEW2_DIR_NAME: &str = "webview2";
/// @brief Pointer file under default roaming dir storing an overridden custom data directory path.
pub const DATA_DIR_POINTER_FILE: &str = "data-dir.txt";
/// @brief Primary configuration JSON filename.
pub const CONFIG_FILE_NAME: &str = "config.json";
/// @brief Temporary configuration JSON filename used before atomic rename.
pub const CONFIG_TMP_FILE_NAME: &str = "config.json.tmp";
/// @brief Backup filename prefix for corrupted configuration files.
pub const CONFIG_BACKUP_PREFIX: &str = "config.json.bak.";
/// @brief Date placeholder supported inside archive filename templates.
pub const FILENAME_DATE_PLACEHOLDER: &str = "{{date}}";
const SAMPLE_DATE_TOKEN: &str = "2000-01-01";
const WRITE_PROBE_PREFIX: &str = ".selask-write-probe-";

/// @brief Resolve the default roaming data directory for standard (non-portable) installations.
pub fn default_roaming_data_dir(
    exe_dir: &Path,
    fallback_roaming_dir: Option<&Path>,
) -> PathBuf {
    let roaming_root = fallback_roaming_dir
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(|| exe_dir.to_path_buf());
    roaming_root.join(APP_DIR_NAME)
}

/// @brief Resolve runtime directories using `exe_path`'s parent directory (never CWD).
pub fn resolve_runtime_paths(
    exe_path: &Path,
    fallback_roaming_dir: Option<&Path>,
) -> RuntimePaths {
    let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new(""));
    let is_portable = exe_dir.join(PORTABLE_MARKER_FILE).is_file();
    let data_dir = if is_portable {
        exe_dir.join(PORTABLE_DATA_DIR_NAME)
    } else {
        let default_dir = default_roaming_data_dir(exe_dir, fallback_roaming_dir);
        read_custom_data_dir_pointer(&default_dir).unwrap_or(default_dir)
    };
    RuntimePaths {
        is_portable,
        app_dir: exe_dir.to_path_buf(),
        pets_dir: data_dir.join(PETS_DIR_NAME),
        webview2_data_dir: data_dir.join(WEBVIEW2_DIR_NAME),
        data_dir,
    }
}

fn read_custom_data_dir_pointer(default_roaming_dir: &Path) -> Option<PathBuf> {
    let pointer = default_roaming_dir.join(DATA_DIR_POINTER_FILE);
    let raw = fs::read_to_string(pointer).ok()?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        Some(path)
    } else {
        None
    }
}

/// @brief Migrate core user data into `target_dir` and update the standard-mode pointer file.
pub fn migrate_and_set_data_dir(
    current_data_dir: &Path,
    default_roaming_dir: &Path,
    target_dir: &Path,
) -> Result<PathBuf, AppError> {
    let raw = target_dir.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "配置与数据目录不能为空",
        ));
    }
    let target = PathBuf::from(trimmed);
    if !target.is_absolute() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "配置与数据目录必须是绝对路径",
        ));
    }
    if target.is_file() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "目标路径不能指向已存在的普通文件",
        ));
    }
    ensure_dir(&target)?;
    verify_dir_writable(&target, "配置与数据目录不可写或无权限创建文件")?;

    let is_same = same_path_loosely(current_data_dir, &target);
    if !is_same {
        if let (Ok(cur_canon), Ok(tgt_canon)) = (
            current_data_dir.canonicalize(),
            target.canonicalize(),
        ) {
            if tgt_canon.starts_with(&cur_canon) {
                return Err(AppError::new(
                    ErrorCode::ConfigInvalid,
                    "新的数据目录不能位于当前数据目录内部",
                ));
            }
        }
        // Preserve existing config/history in target (e.g. pointing a fresh install at prior backup).
        for file_name in [CONFIG_FILE_NAME, "history-index.json"] {
            let src = current_data_dir.join(file_name);
            let dst = target.join(file_name);
            if src.is_file() && !dst.exists() {
                fs::copy(&src, &dst).map_err(|err| {
                    AppError::with_detail(
                        ErrorCode::SystemError,
                        "迁移配置数据到新目录失败",
                        format!("copy {file_name} failed: {err}"),
                    )
                })?;
            }
        }
        let src_pets = current_data_dir.join(PETS_DIR_NAME);
        if src_pets.is_dir() {
            copy_dir_recursive(&src_pets, &target.join(PETS_DIR_NAME))?;
        }
    }

    ensure_dir(default_roaming_dir)?;
    let pointer = default_roaming_dir.join(DATA_DIR_POINTER_FILE);
    if same_path_loosely(&target, default_roaming_dir) {
        if pointer.exists() {
            fs::remove_file(&pointer).map_err(|err| {
                AppError::with_detail(
                    ErrorCode::SystemError,
                    "清理自定义数据目录指针失败",
                    format!("remove pointer failed: {err}"),
                )
            })?;
        }
    } else {
        let tmp = default_roaming_dir.join("data-dir.txt.tmp");
        fs::write(&tmp, target.to_string_lossy().as_bytes()).map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "写入数据目录配置失败",
                format!("write pointer tmp failed: {err}"),
            )
        })?;
        fs::rename(&tmp, &pointer).map_err(|err| {
            let _ = fs::remove_file(&tmp);
            AppError::with_detail(
                ErrorCode::SystemError,
                "保存数据目录配置失败",
                format!("rename pointer failed: {err}"),
            )
        })?;
    }

    Ok(target)
}

fn same_path_loosely(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.canonicalize()
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    norm(a) == norm(b)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), AppError> {
    ensure_dir(dst)?;
    if let (Ok(src_canon), Ok(dst_canon)) = (src.canonicalize(), dst.canonicalize()) {
        if dst_canon.starts_with(&src_canon) {
            return Err(AppError::new(
                ErrorCode::ConfigInvalid,
                "目标目录不能嵌套在源目录内部",
            ));
        }
    }
    let entries = fs::read_dir(src).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "读取自定义宠物目录失败",
            format!("read_dir failed: {err}"),
        )
    })?;
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if file_type.is_file() && !target.exists() {
            fs::copy(&path, &target).map_err(|err| {
                AppError::with_detail(
                    ErrorCode::SystemError,
                    "迁移自定义宠物资源失败",
                    format!("copy pet file failed: {err}"),
                )
            })?;
        }
    }
    Ok(())
}

/// @brief Manages loading, validating, and atomically persisting `config.json`.
pub struct ConfigStore {
    paths: RuntimePaths,
    cipher: Arc<dyn SecretCipher>,
    config: StoredAppConfig,
}

impl ConfigStore {
    /// @brief Load `config.json` from `paths.data_dir`, creating defaults or backing up corrupt JSON.
    pub fn load(paths: RuntimePaths, cipher: Arc<dyn SecretCipher>) -> Result<Self, AppError> {
        ensure_dir(&paths.data_dir)?;
        let config_path = paths.data_dir.join(CONFIG_FILE_NAME);
        if !config_path.exists() {
            let store = Self {
                config: default_config(&paths.data_dir),
                paths,
                cipher,
            };
            store.save()?;
            crate::log_info!("config", "created default config file");
            return Ok(store);
        }

        let raw = fs::read(&config_path).map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "读取配置文件失败",
                format!("read config io error: {err}"),
            )
        })?;

        match serde_json::from_slice::<StoredAppConfig>(&raw) {
            Ok(mut config) => {
                let mut migrated = false;
                for action in &mut config.actions {
                    if action.id == "translate"
                        && action.system_prompt.as_deref() == Some(LEGACY_DEFAULT_TRANSLATE_PROMPT)
                    {
                        action.system_prompt = Some(DEFAULT_TRANSLATE_PROMPT.to_string());
                        migrated = true;
                    }
                }
                let store = Self {
                    paths,
                    cipher,
                    config,
                };
                if migrated {
                    store.save()?;
                }
                Ok(store)
            }
            Err(err) => {
                let backup_name = backup_corrupt_config(&paths.data_dir, &config_path)?;
                crate::log_warn!(
                    "config",
                    "corrupt config backed up to {backup_name}, parse error: {err}"
                );
                let store = Self {
                    config: default_config(&paths.data_dir),
                    paths,
                    cipher,
                };
                store.save()?;
                Ok(store)
            }
        }
    }

    /// @brief Persist the current configuration atomically via `config.json.tmp` and rename.
    pub fn save(&self) -> Result<(), AppError> {
        write_config_atomic(&self.paths.data_dir, &self.config)
    }

    /// @brief Return the resolved runtime paths.
    pub fn paths(&self) -> &RuntimePaths {
        &self.paths
    }

    /// @brief Return the current stored configuration snapshot.
    pub fn config(&self) -> &StoredAppConfig {
        &self.config
    }

    /// @brief Return the underlying secret cipher instance.
    pub fn cipher(&self) -> &dyn SecretCipher {
        self.cipher.as_ref()
    }

    /// @brief Build a frontend-safe configuration view without exposing plaintext secrets.
    pub fn to_view(&self, autostart_enabled: bool) -> AppConfigView {
        AppConfigView {
            version: self.config.version,
            is_portable: self.paths.is_portable,
            app_dir: self.paths.app_dir.to_string_lossy().into_owned(),
            data_dir: self.paths.data_dir.to_string_lossy().into_owned(),
            theme: self.config.theme,
            active_pet_id: self.config.active_pet_id.clone(),
            default_profile_id: self.config.default_profile_id.clone(),
            pet_position: self.config.pet_position,
            selection_paused: self.config.selection_paused,
            autostart_enabled,
            blacklist: self.config.blacklist.clone(),
            api_profiles: self
                .config
                .api_profiles
                .iter()
                .map(|profile| profile.to_view(self.cipher.as_ref()))
                .collect(),
            actions: self.config.actions.clone(),
            archive: self.config.archive.clone(),
            reply_style: self.config.reply_style.clone(),
            custom_reply_style_prompt: self.config.custom_reply_style_prompt.clone(),
        }
    }

    /// @brief Create or update an API profile applying validation and three-state `api_key` rules.
    pub fn save_api_profile(&mut self, input: ApiProfileUpsertInput) -> Result<String, AppError> {
        let extra_params_json = validate_api_profile_input(&input)?;
        let mut next = self.config.clone();
        let existing_index = match input.id.as_deref() {
            Some(id) => {
                let pos = next
                    .api_profiles
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or_else(|| AppError::new(ErrorCode::ProfileNotFound, "指定的 API 配置不存在"))?;
                Some(pos)
            }
            None => None,
        };
        let existing = existing_index.map(|idx| &next.api_profiles[idx]);
        let (encrypted_api_key, key_mask) =
            resolve_api_key_update(self.cipher.as_ref(), existing, input.api_key.as_deref())?;
        let id = input.id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let stored = StoredApiProfile {
            id: id.clone(),
            name: input.name.trim().to_string(),
            protocol: input.protocol,
            base_url: input.base_url.trim().to_string(),
            model: input.model.trim().to_string(),
            encrypted_api_key,
            key_mask,
            temperature: input.temperature,
            max_tokens: input.max_tokens,
            top_p: input.top_p,
            timeout_sec: input.timeout_sec,
            extra_params_json,
            thinking_depth: input.thinking_depth,
        };
        if let Some(idx) = existing_index {
            next.api_profiles[idx] = stored;
        } else {
            next.api_profiles.push(stored);
        }
        let default_missing = match next.default_profile_id.as_deref() {
            Some(def_id) => !next.api_profiles.iter().any(|p| p.id == def_id),
            None => true,
        };
        if default_missing {
            next.default_profile_id = Some(id.clone());
        }
        self.commit(next)?;
        Ok(id)
    }

    /// @brief Delete an API profile and clear references from actions and archive annotation config.
    pub fn delete_api_profile(&mut self, profile_id: &str) -> Result<(), AppError> {
        let mut next = self.config.clone();
        let pos = next
            .api_profiles
            .iter()
            .position(|p| p.id == profile_id)
            .ok_or_else(|| AppError::new(ErrorCode::ProfileNotFound, "指定的 API 配置不存在"))?;
        next.api_profiles.remove(pos);
        for action in &mut next.actions {
            if action.profile_id.as_deref() == Some(profile_id) {
                action.profile_id = None;
            }
        }
        if next.archive.annotation_profile_id.as_deref() == Some(profile_id) {
            next.archive.annotation_profile_id = None;
        }
        if next.default_profile_id.as_deref() == Some(profile_id) {
            next.default_profile_id = next.api_profiles.first().map(|p| p.id.clone());
        }
        self.commit(next)
    }

    /// @brief Validate and replace the configured action bar items.
    pub fn save_actions(&mut self, actions: Vec<ActionItem>) -> Result<(), AppError> {
        validate_actions(&actions)?;
        let mut next = self.config.clone();
        next.actions = actions;
        self.commit(next)
    }

    /// @brief Apply a validated partial update to general application settings.
    pub fn update_general(&mut self, patch: GeneralConfigPatch) -> Result<(), AppError> {
        let mut next = self.config.clone();
        if let Some(theme) = patch.theme {
            next.theme = theme;
        }
        if let Some(active_pet_id) = patch.active_pet_id {
            let trimmed = active_pet_id.trim();
            if trimmed.is_empty() {
                return Err(AppError::new(ErrorCode::ConfigInvalid, "宠物标识不能为空"));
            }
            next.active_pet_id = trimmed.to_string();
        }
        if let Some(default_profile_id) = patch.default_profile_id {
            let trimmed = default_profile_id.trim();
            if trimmed.is_empty() {
                next.default_profile_id = None;
            } else if next.api_profiles.iter().any(|p| p.id == trimmed) {
                next.default_profile_id = Some(trimmed.to_string());
            } else {
                return Err(AppError::new(
                    ErrorCode::ProfileNotFound,
                    "指定的默认 API 配置不存在",
                ));
            }
        }
        if let Some(paused) = patch.selection_paused {
            next.selection_paused = paused;
        }
        if let Some(blacklist) = patch.blacklist {
            next.blacklist = blacklist
                .into_iter()
                .map(|entry| entry.trim().to_ascii_lowercase())
                .filter(|entry| !entry.is_empty())
                .collect();
        }
        if let Some(mut archive) = patch.archive {
            archive.root_dir = archive.root_dir.trim().to_string();
            validate_archive_config(&archive)?;
            next.archive = archive;
        }
        if let Some(reply_style) = patch.reply_style {
            let trimmed = reply_style.trim();
            if trimmed.is_empty() {
                return Err(AppError::new(ErrorCode::ConfigInvalid, "回复风格不能为空"));
            }
            next.reply_style = trimmed.to_string();
        }
        if let Some(custom_style) = patch.custom_reply_style_prompt {
            next.custom_reply_style_prompt = custom_style.trim().to_string();
        }
        self.commit(next)
    }

    /// @brief Reset the specified configuration scope to defaults while keeping all API profiles.
    pub fn reset_defaults(&mut self, scope: ResetScope) -> Result<(), AppError> {
        let mut next = self.config.clone();
        match scope {
            ResetScope::Actions => {
                next.actions = default_actions();
            }
            ResetScope::ArchiveTemplate => {
                next.archive.filename_template = DEFAULT_ARCHIVE_FILENAME_TEMPLATE.to_string();
                next.archive.content_template = DEFAULT_ARCHIVE_CONTENT_TEMPLATE.to_string();
                next.archive.annotation_prompt = DEFAULT_ANNOTATION_PROMPT.to_string();
            }
        }
        self.commit(next)
    }

    /// @brief Persist the desktop pet's snapped physical-pixel position.
    pub fn set_pet_position(&mut self, pos: PetPosition) -> Result<(), AppError> {
        let mut next = self.config.clone();
        next.pet_position = Some(pos);
        self.commit(next)
    }

    /// @brief Update the active pet identifier (e.g. fallback to `"octo"` after custom deletion).
    pub fn set_active_pet_id(&mut self, pet_id: &str) -> Result<(), AppError> {
        let trimmed = pet_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(ErrorCode::ConfigInvalid, "宠物标识不能为空"));
        }
        let mut next = self.config.clone();
        next.active_pet_id = trimmed.to_string();
        self.commit(next)
    }

    /// @brief Resolve a saved API profile into a runtime LLM profile with decrypted optional key.
    pub fn resolve_llm_profile(&self, profile_id: &str) -> Result<ResolvedLlmProfile, AppError> {
        let stored = self
            .config
            .api_profiles
            .iter()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| AppError::new(ErrorCode::ProfileNotFound, "指定的 API 配置不存在"))?;
        let api_key = decrypt_optional_key(self.cipher.as_ref(), stored)?;
        Ok(ResolvedLlmProfile {
            protocol: stored.protocol,
            base_url: stored.base_url.clone(),
            model: stored.model.clone(),
            api_key,
            temperature: stored.temperature,
            max_tokens: stored.max_tokens,
            top_p: stored.top_p,
            timeout_sec: stored.timeout_sec,
            extra_params_json: stored.extra_params_json.clone(),
            thinking_depth: stored.thinking_depth,
        })
    }

    /// @brief Resolve an unsaved draft profile for connection testing, reusing stored ciphertext if `api_key` is `None`.
    pub fn resolve_draft_llm_profile(
        &self,
        draft: &ApiProfileUpsertInput,
    ) -> Result<ResolvedLlmProfile, AppError> {
        let extra_params_json = validate_api_profile_input(draft)?;
        let api_key = self.resolve_draft_key(draft)?;
        Ok(ResolvedLlmProfile {
            protocol: draft.protocol,
            base_url: draft.base_url.trim().to_string(),
            model: draft.model.trim().to_string(),
            api_key,
            temperature: draft.temperature,
            max_tokens: draft.max_tokens,
            top_p: draft.top_p,
            timeout_sec: draft.timeout_sec,
            extra_params_json,
            thinking_depth: draft.thinking_depth,
        })
    }

    /// @brief Resolve a draft profile for fetching upstream model IDs (does not require `name` or `model`).
    pub fn resolve_draft_for_models(
        &self,
        draft: &ApiProfileUpsertInput,
    ) -> Result<ResolvedLlmProfile, AppError> {
        let base_url = draft.base_url.trim();
        if !is_http_url(base_url) {
            return Err(AppError::new(
                ErrorCode::ConfigInvalid,
                "Base URL 必须以 http:// 或 https:// 开头",
            ));
        }
        if !(MIN_TIMEOUT_SEC..=MAX_TIMEOUT_SEC).contains(&draft.timeout_sec) {
            return Err(AppError::new(
                ErrorCode::ConfigInvalid,
                format!("超时时间必须在 {MIN_TIMEOUT_SEC} 到 {MAX_TIMEOUT_SEC} 秒之间"),
            ));
        }
        let api_key = self.resolve_draft_key(draft)?;
        Ok(ResolvedLlmProfile {
            protocol: draft.protocol,
            base_url: base_url.to_string(),
            model: draft.model.trim().to_string(),
            api_key,
            temperature: None,
            max_tokens: None,
            top_p: None,
            timeout_sec: draft.timeout_sec,
            extra_params_json: None,
            thinking_depth: ThinkingDepth::Off,
        })
    }

    fn resolve_draft_key(&self, draft: &ApiProfileUpsertInput) -> Result<Option<String>, AppError> {
        match draft.api_key.as_deref() {
            Some("") => Ok(None),
            Some(plain) => Ok(Some(plain.to_string())),
            None => match draft.id.as_deref() {
                Some(id) => {
                    let stored = self
                        .config
                        .api_profiles
                        .iter()
                        .find(|p| p.id == id)
                        .ok_or_else(|| {
                            AppError::new(ErrorCode::ProfileNotFound, "指定的 API 配置不存在")
                        })?;
                    decrypt_optional_key(self.cipher.as_ref(), stored)
                }
                None => Ok(None),
            },
        }
    }

    fn commit(&mut self, next: StoredAppConfig) -> Result<(), AppError> {
        write_config_atomic(&self.paths.data_dir, &next)?;
        self.config = next;
        Ok(())
    }
}

fn ensure_dir(dir: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dir).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "创建配置目录失败",
            format!("create_dir_all failed: {err}"),
        )
    })
}

fn write_config_atomic(data_dir: &Path, config: &StoredAppConfig) -> Result<(), AppError> {
    ensure_dir(data_dir)?;
    let mut bytes = serde_json::to_vec_pretty(config).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "序列化配置失败",
            format!("serialize config failed: {err}"),
        )
    })?;
    bytes.push(b'\n');

    let tmp_path = data_dir.join(CONFIG_TMP_FILE_NAME);
    let config_path = data_dir.join(CONFIG_FILE_NAME);
    fs::write(&tmp_path, &bytes).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "写入临时配置文件失败",
            format!("write temp config failed: {err}"),
        )
    })?;
    fs::rename(&tmp_path, &config_path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        AppError::with_detail(
            ErrorCode::SystemError,
            "替换配置文件失败",
            format!("rename config failed: {err}"),
        )
    })
}

fn backup_corrupt_config(data_dir: &Path, config_path: &Path) -> Result<String, AppError> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let backup_name = format!("{CONFIG_BACKUP_PREFIX}{ts}");
    let backup_path = data_dir.join(&backup_name);
    fs::rename(config_path, &backup_path).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "备份损坏的配置文件失败",
            format!("backup config failed: {err}"),
        )
    })?;
    Ok(backup_name)
}

fn decrypt_optional_key(
    cipher: &dyn SecretCipher,
    stored: &StoredApiProfile,
) -> Result<Option<String>, AppError> {
    match stored.encrypted_api_key.as_deref().filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(ciphertext) => cipher.decrypt(ciphertext).map(Some),
    }
}

fn validate_api_profile_input(
    input: &ApiProfileUpsertInput,
) -> Result<Option<String>, AppError> {
    if input.name.trim().is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "API 配置名称不能为空"));
    }
    let base_url = input.base_url.trim();
    if !is_http_url(base_url) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "Base URL 必须以 http:// 或 https:// 开头",
        ));
    }
    if input.model.trim().is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "模型名称不能为空"));
    }
    if !(MIN_TIMEOUT_SEC..=MAX_TIMEOUT_SEC).contains(&input.timeout_sec) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            format!("超时时间必须在 {MIN_TIMEOUT_SEC} 到 {MAX_TIMEOUT_SEC} 秒之间"),
        ));
    }
    let Some(raw) = input.extra_params_json.as_deref() else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed).map_err(|_| {
        AppError::new(ErrorCode::ConfigInvalid, "额外参数必须是合法的 JSON 对象")
    })?;
    if !parsed.is_object() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "额外参数必须是合法的 JSON 对象",
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn is_http_url(value: &str) -> bool {
    value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
        .is_some_and(|rest| !rest.is_empty())
}

fn validate_actions(actions: &[ActionItem]) -> Result<(), AppError> {
    let mut seen_ids = HashSet::with_capacity(actions.len());
    for action in actions {
        let id = action.id.trim();
        if id.is_empty() || !seen_ids.insert(id) {
            return Err(AppError::new(
                ErrorCode::ConfigInvalid,
                "动作 ID 不能为空且不能重复",
            ));
        }
        if action.name.trim().is_empty() {
            return Err(AppError::new(ErrorCode::ConfigInvalid, "动作名称不能为空"));
        }
        if !ALLOWED_ACTION_ICONS.contains(&action.icon.as_str()) {
            return Err(AppError::new(
                ErrorCode::ConfigInvalid,
                "动作图标不在允许的白名单中",
            ));
        }
        if action.kind == ActionKind::Search {
            let valid_url = action
                .url_template
                .as_deref()
                .map(str::trim)
                .is_some_and(|tpl| is_http_url(tpl) && tpl.contains(SEARCH_QUERY_PLACEHOLDER));
            if !valid_url {
                return Err(AppError::new(
                    ErrorCode::ConfigInvalid,
                    "搜索动作 URL 必须以 http:// 或 https:// 开头并包含 {{query}}",
                ));
            }
        }
    }
    Ok(())
}

fn validate_archive_config(archive: &ArchiveConfig) -> Result<(), AppError> {
    let root_dir = archive.root_dir.trim();
    if root_dir.is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "归档目录不能为空"));
    }
    let Some(ancestor) = find_existing_ancestor(Path::new(root_dir)) else {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "归档目录不存在有效的上级目录",
        ));
    };
    if ancestor.is_file() || !ancestor.is_dir() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "归档目录不能指向已存在的普通文件",
        ));
    }
    verify_dir_writable(ancestor, "归档目录不可写或无权限创建文件")?;
    validate_filename_template(&archive.filename_template)
}

fn find_existing_ancestor(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|candidate| !candidate.as_os_str().is_empty() && candidate.exists())
}

fn verify_dir_writable(dir: &Path, err_message: &str) -> Result<(), AppError> {
    let probe_path = dir.join(format!("{WRITE_PROBE_PREFIX}{}.tmp", Uuid::new_v4()));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_path)
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::ConfigInvalid,
                err_message,
                format!("write probe failed: {err}"),
            )
        })?;
    drop(file);
    let _ = fs::remove_file(&probe_path);
    Ok(())
}

/// @brief Validate an archive filename template via the shared archive sanitizer.
pub fn validate_filename_template(template: &str) -> Result<(), AppError> {
    crate::archive::sanitize_filename(template, SAMPLE_DATE_TOKEN).map(|_| ())
}

fn resolve_api_key_update(
    cipher: &dyn SecretCipher,
    existing: Option<&StoredApiProfile>,
    api_key: Option<&str>,
) -> Result<(Option<String>, Option<String>), AppError> {
    match (existing, api_key) {
        (Some(profile), None) => Ok((profile.encrypted_api_key.clone(), profile.key_mask.clone())),
        (None, None) | (_, Some("")) => Ok((None, None)),
        (_, Some(plain)) => Ok((Some(cipher.encrypt(plain)?), Some(mask_api_key(plain)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::model::MASK_PLACEHOLDER;
    use std::sync::Mutex;
    use tempfile::TempDir;

    static CWD_LOCK: Mutex<()> = Mutex::new(());

    struct CwdGuard(std::path::PathBuf);

    impl CwdGuard {
        fn enter(dir: &Path) -> Self {
            let previous = std::env::current_dir().expect("read current dir");
            std::env::set_current_dir(dir).expect("switch current dir");
            Self(previous)
        }
    }

    impl Drop for CwdGuard {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }

    #[test]
    fn tc_001_portable_mode_uses_exe_dir_regardless_of_cwd() {
        let _lock = CWD_LOCK.lock().expect("lock cwd");
        let exe_dir = TempDir::new().expect("create exe_dir");
        let other_cwd = TempDir::new().expect("create other_cwd");
        let roaming = TempDir::new().expect("create roaming");
        fs::write(exe_dir.path().join(PORTABLE_MARKER_FILE), b"").expect("create portable marker");
        let exe_path = exe_dir.path().join("selask.exe");

        let paths = {
            let _guard = CwdGuard::enter(other_cwd.path());
            resolve_runtime_paths(&exe_path, Some(roaming.path()))
        };

        let expected_data = exe_dir.path().join(PORTABLE_DATA_DIR_NAME);
        assert!(paths.is_portable);
        assert_eq!(paths.data_dir, expected_data);
        assert_eq!(paths.pets_dir, expected_data.join(PETS_DIR_NAME));
        assert_eq!(
            paths.webview2_data_dir,
            expected_data.join(WEBVIEW2_DIR_NAME)
        );
    }

    #[test]
    fn tc_002_standard_mode_uses_fallback_roaming_selask_dir() {
        let exe_dir = TempDir::new().expect("create exe_dir");
        let roaming = TempDir::new().expect("create roaming");
        let exe_path = exe_dir.path().join("selask.exe");

        let paths = resolve_runtime_paths(&exe_path, Some(roaming.path()));

        let expected_data = roaming.path().join(APP_DIR_NAME);
        assert!(!paths.is_portable);
        assert_eq!(paths.data_dir, expected_data);
        assert_eq!(paths.pets_dir, expected_data.join(PETS_DIR_NAME));
        assert_eq!(
            paths.webview2_data_dir,
            expected_data.join(WEBVIEW2_DIR_NAME)
        );
    }

    #[test]
    fn custom_data_dir_pointer_migrates_files_and_resolves_on_restart() {
        let exe_dir = TempDir::new().expect("create exe_dir");
        let roaming = TempDir::new().expect("create roaming");
        let custom = TempDir::new().expect("create custom");
        let exe_path = exe_dir.path().join("selask.exe");
        let default_data = roaming.path().join(APP_DIR_NAME);
        fs::create_dir_all(default_data.join(PETS_DIR_NAME).join("my-pet")).expect("mkdir pets");
        fs::write(default_data.join(CONFIG_FILE_NAME), b"{\"version\":1}").expect("write cfg");
        fs::write(default_data.join(PETS_DIR_NAME).join("my-pet").join("pet.json"), b"{}").expect("write pet");

        let migrated = migrate_and_set_data_dir(&default_data, &default_data, custom.path())
            .expect("migrate data dir");
        assert_eq!(migrated, custom.path());
        assert!(custom.path().join(CONFIG_FILE_NAME).is_file());
        assert!(custom.path().join(PETS_DIR_NAME).join("my-pet").join("pet.json").is_file());

        let resolved = resolve_runtime_paths(&exe_path, Some(roaming.path()));
        assert_eq!(resolved.data_dir, custom.path());

        // Switching back to default clears the pointer file.
        migrate_and_set_data_dir(custom.path(), &default_data, &default_data)
            .expect("restore default dir");
        assert!(!default_data.join(DATA_DIR_POINTER_FILE).exists());
        let restored = resolve_runtime_paths(&exe_path, Some(roaming.path()));
        assert_eq!(restored.data_dir, default_data);

        // Reject nested target inside current data dir.
        let nested = default_data.join(PETS_DIR_NAME).join("nested");
        let err = migrate_and_set_data_dir(&default_data, &default_data, &nested)
            .expect_err("must reject nested subdirectory");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        // Preserve existing config.json when pointing at a pre-populated backup folder.
        let backup = TempDir::new().expect("create backup");
        fs::write(backup.path().join(CONFIG_FILE_NAME), b"{\"existing\":true}").expect("write existing");
        migrate_and_set_data_dir(&default_data, &default_data, backup.path())
            .expect("preserve existing backup");
        assert_eq!(
            fs::read_to_string(backup.path().join(CONFIG_FILE_NAME)).expect("read preserved"),
            "{\"existing\":true}"
        );
    }

    #[derive(Debug, Default)]
    struct MockCipher {
        fail_decrypt: bool,
    }

    impl MockCipher {
        fn ok() -> Arc<Self> {
            Arc::new(Self {
                fail_decrypt: false,
            })
        }

        fn failing_decrypt() -> Arc<Self> {
            Arc::new(Self { fail_decrypt: true })
        }
    }

    impl SecretCipher for MockCipher {
        fn encrypt(&self, plain: &str) -> Result<String, AppError> {
            let reversed: String = plain.chars().rev().collect();
            Ok(format!("enc:{reversed}"))
        }

        fn decrypt(&self, cipher_b64: &str) -> Result<String, AppError> {
            if self.fail_decrypt {
                return Err(AppError::new(
                    ErrorCode::KeyDecryptFailed,
                    "mock decrypt failed",
                ));
            }
            let body = cipher_b64.strip_prefix("enc:").ok_or_else(|| {
                AppError::new(ErrorCode::KeyDecryptFailed, "mock invalid ciphertext")
            })?;
            Ok(body.chars().rev().collect())
        }
    }

    fn temp_runtime_paths(root: &TempDir) -> RuntimePaths {
        let data_dir = root.path().join("data");
        RuntimePaths {
            is_portable: true,
            app_dir: root.path().to_path_buf(),
            pets_dir: data_dir.join(PETS_DIR_NAME),
            webview2_data_dir: data_dir.join(WEBVIEW2_DIR_NAME),
            data_dir,
        }
    }

    #[test]
    fn tc_003_first_launch_creates_default_config_file() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);

        let store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("load defaults");
        let config_path = paths.data_dir.join(CONFIG_FILE_NAME);
        assert!(config_path.is_file());
        assert_eq!(store.config().version, CONFIG_VERSION);
        assert_eq!(store.config().theme, ThemeMode::Light);
        assert_eq!(store.config().active_pet_id, DEFAULT_ACTIVE_PET_ID);
        assert_eq!(store.config().actions.len(), 5);
        assert!(store.config().actions.iter().all(|a| a.builtin));
        assert!(store
            .config()
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Ai)
            .all(|a| a.profile_id.is_none()));
        assert!(!paths.data_dir.join(CONFIG_TMP_FILE_NAME).exists());
    }

    #[test]
    fn tc_004_corrupt_config_is_backed_up_and_reset_to_defaults() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        fs::create_dir_all(&paths.data_dir).expect("create data_dir");
        let corrupt_payload = b"{not valid json";
        fs::write(paths.data_dir.join(CONFIG_FILE_NAME), corrupt_payload).expect("write corrupt");

        let store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("recover defaults");
        assert_eq!(store.config().theme, ThemeMode::Light);
        assert_eq!(store.config().actions.len(), 5);

        let backups: Vec<PathBuf> = fs::read_dir(&paths.data_dir)
            .expect("read data_dir")
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(CONFIG_BACKUP_PREFIX))
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).expect("read backup"), corrupt_payload);
    }

    fn sample_profile_input(id: Option<String>, api_key: Option<&str>) -> ApiProfileUpsertInput {
        ApiProfileUpsertInput {
            id,
            name: "DeepSeek".to_string(),
            protocol: LlmProtocol::OpenaiCompat,
            base_url: "https://api.example.com/v1".to_string(),
            model: "deepseek-chat".to_string(),
            api_key: api_key.map(str::to_string),
            temperature: Some(0.3),
            max_tokens: None,
            top_p: None,
            timeout_sec: DEFAULT_TIMEOUT_SEC,
            extra_params_json: None,
            thinking_depth: ThinkingDepth::Off,
        }
    }

    #[test]
    fn tc_005_save_profile_encrypts_key_and_masks_view() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("load");
        let secret = "sk-1234567890abcd";

        store
            .save_api_profile(sample_profile_input(None, Some(secret)))
            .expect("save profile");

        let disk_json = fs::read_to_string(paths.data_dir.join(CONFIG_FILE_NAME)).expect("read");
        assert!(!disk_json.contains(secret));

        let view = store.to_view(false);
        assert_eq!(view.api_profiles.len(), 1);
        let profile = &view.api_profiles[0];
        assert!(profile.has_api_key);
        assert_eq!(profile.key_mask.as_deref(), Some("sk-****abcd"));
        assert!(!profile.key_decrypt_failed);
        assert_eq!(mask_api_key("short"), MASK_PLACEHOLDER);
    }

    #[test]
    fn tc_006_new_profile_none_or_empty_key_means_no_key() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");

        store
            .save_api_profile(sample_profile_input(None, None))
            .expect("save none key");
        store
            .save_api_profile(sample_profile_input(None, Some("")))
            .expect("save empty key");

        let view = store.to_view(false);
        assert_eq!(view.api_profiles.len(), 2);
        for profile in &view.api_profiles {
            assert!(!profile.has_api_key);
            assert!(!profile.key_decrypt_failed);
            assert_eq!(profile.key_mask, None);
        }
    }

    #[test]
    fn tc_007_decrypt_failure_sets_flag_and_clears_mask_in_view() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("load");
        store
            .save_api_profile(sample_profile_input(None, Some("sk-1234567890abcd")))
            .expect("save");

        let reloaded = ConfigStore::load(paths, MockCipher::failing_decrypt()).expect("reload");
        let profile = &reloaded.to_view(false).api_profiles[0];
        assert!(profile.has_api_key);
        assert!(profile.key_decrypt_failed);
        assert_eq!(profile.key_mask, None);
    }

    #[test]
    fn tc_008_edit_profile_with_none_key_preserves_undecryptable_ciphertext() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("load");
        let id = store
            .save_api_profile(sample_profile_input(None, Some("sk-1234567890abcd")))
            .expect("save");
        let original_cipher = store.config().api_profiles[0].encrypted_api_key.clone();
        let original_mask = store.config().api_profiles[0].key_mask.clone();

        let mut reloaded =
            ConfigStore::load(paths, MockCipher::failing_decrypt()).expect("reload");
        let mut edit = sample_profile_input(Some(id), None);
        edit.name = "Renamed".to_string();
        reloaded.save_api_profile(edit).expect("edit name only");

        assert_eq!(reloaded.config().api_profiles[0].name, "Renamed");
        assert_eq!(
            reloaded.config().api_profiles[0].encrypted_api_key,
            original_cipher
        );
        assert_eq!(reloaded.config().api_profiles[0].key_mask, original_mask);
        let view = reloaded.to_view(false);
        assert!(view.api_profiles[0].has_api_key);
        assert!(view.api_profiles[0].key_decrypt_failed);
        assert_eq!(view.api_profiles[0].key_mask, None);
    }

    #[test]
    fn tc_009_edit_profile_with_empty_key_explicitly_clears_secret() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");
        let id = store
            .save_api_profile(sample_profile_input(None, Some("sk-1234567890abcd")))
            .expect("save");

        store
            .save_api_profile(sample_profile_input(Some(id), Some("")))
            .expect("clear key");

        assert_eq!(store.config().api_profiles[0].encrypted_api_key, None);
        let view = store.to_view(false);
        let profile = &view.api_profiles[0];
        assert!(!profile.has_api_key);
        assert!(!profile.key_decrypt_failed);
        assert_eq!(profile.key_mask, None);
    }

    #[test]
    fn tc_010_invalid_profile_input_returns_config_invalid_without_writing_disk() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths.clone(), MockCipher::ok()).expect("load");
        let config_path = paths.data_dir.join(CONFIG_FILE_NAME);
        let before = fs::read(&config_path).expect("read before");

        let mut bad_timeout = sample_profile_input(None, None);
        bad_timeout.timeout_sec = 2;
        let mut bad_url = sample_profile_input(None, None);
        bad_url.base_url = "ftp://x".to_string();
        let mut bad_json = sample_profile_input(None, None);
        bad_json.extra_params_json = Some("{bad".to_string());
        let mut array_json = sample_profile_input(None, None);
        array_json.extra_params_json = Some("[1,2]".to_string());
        let mut empty_name = sample_profile_input(None, None);
        empty_name.name = "   ".to_string();

        for invalid in [bad_timeout, bad_url, bad_json, array_json, empty_name] {
            let err = store.save_api_profile(invalid).expect_err("must reject");
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }

        assert!(store.config().api_profiles.is_empty());
        assert_eq!(fs::read(&config_path).expect("read after"), before);
    }

    #[test]
    fn tc_011_delete_profile_cascades_references_and_rejects_missing_id() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");
        let id = store
            .save_api_profile(sample_profile_input(None, Some("sk-1234567890abcd")))
            .expect("save");

        let mut next = store.config().clone();
        next.actions
            .iter_mut()
            .find(|a| a.id == "explain")
            .expect("explain action")
            .profile_id = Some(id.clone());
        next.archive.annotation_profile_id = Some(id.clone());
        store.commit(next).expect("seed references");

        store.delete_api_profile(&id).expect("delete profile");
        assert!(store.config().api_profiles.is_empty());
        assert_eq!(
            store
                .config()
                .actions
                .iter()
                .find(|a| a.id == "explain")
                .expect("explain action")
                .profile_id,
            None
        );
        assert_eq!(store.config().archive.annotation_profile_id, None);

        let err = store
            .delete_api_profile("missing-id")
            .expect_err("missing id must fail");
        assert_eq!(err.code, ErrorCode::ProfileNotFound);
    }

    #[test]
    fn tc_012_save_actions_allows_unbound_ai_and_rejects_invalid_entries() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");

        let mut actions = default_actions();
        actions.push(ActionItem {
            id: "custom-ai".to_string(),
            name: "润色".to_string(),
            icon: "wand-2".to_string(),
            kind: ActionKind::Ai,
            builtin: false,
            enabled: true,
            order: 5,
            profile_id: None,
            system_prompt: None,
            user_prompt_template: Some("{{text}}".to_string()),
            url_template: None,
        });
        store
            .save_actions(actions.clone())
            .expect("ai without profile/prompt must succeed");
        assert_eq!(store.config().actions.len(), 6);

        let mut missing_placeholder = actions.clone();
        missing_placeholder[0].url_template = Some("https://example.com/search".to_string());
        let mut js_scheme = actions.clone();
        js_scheme[0].url_template = Some("javascript:alert({{query}})".to_string());
        let mut bad_icon = actions.clone();
        bad_icon[0].icon = "not-in-whitelist".to_string();
        let mut dup_id = actions.clone();
        dup_id[1].id = dup_id[0].id.clone();
        let mut empty_name = actions.clone();
        empty_name[0].name = " ".to_string();

        for invalid in [missing_placeholder, js_scheme, bad_icon, dup_id, empty_name] {
            let err = store.save_actions(invalid).expect_err("must reject");
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }
        assert_eq!(store.config().actions.len(), 6);
    }

    #[test]
    fn tc_013_reset_defaults_preserves_all_api_profiles_and_ciphertexts() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");

        let id1 = store
            .save_api_profile(sample_profile_input(None, Some("sk-1111111111aaaa")))
            .expect("save first");
        store
            .save_api_profile(sample_profile_input(None, Some("sk-2222222222bbbb")))
            .expect("save second");
        let saved_profiles = store.config().api_profiles.clone();

        store.save_actions(Vec::new()).expect("clear actions");
        let custom_dir = root.path().join("custom-notes").to_string_lossy().into_owned();
        store
            .update_general(GeneralConfigPatch {
                archive: Some(ArchiveConfig {
                    root_dir: custom_dir.clone(),
                    filename_template: "note-{{date}}.md".to_string(),
                    content_template: "custom".to_string(),
                    annotation_profile_id: Some(id1.clone()),
                    annotation_prompt: "custom prompt".to_string(),
                }),
                ..GeneralConfigPatch::default()
            })
            .expect("update archive");

        store
            .reset_defaults(ResetScope::Actions)
            .expect("reset actions");
        assert_eq!(store.config().actions, default_actions());
        assert_eq!(store.config().api_profiles, saved_profiles);

        store
            .reset_defaults(ResetScope::ArchiveTemplate)
            .expect("reset archive template");
        assert_eq!(
            store.config().archive.filename_template,
            DEFAULT_ARCHIVE_FILENAME_TEMPLATE
        );
        assert_eq!(
            store.config().archive.content_template,
            DEFAULT_ARCHIVE_CONTENT_TEMPLATE
        );
        assert_eq!(store.config().archive.root_dir, custom_dir);
        assert_eq!(store.config().archive.annotation_profile_id, Some(id1));
        assert_eq!(store.config().api_profiles, saved_profiles);
    }

    #[test]
    fn update_general_validates_archive_and_normalizes_blacklist() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");

        let file_as_dir = root.path().join("not-a-dir.txt");
        fs::write(&file_as_dir, b"x").expect("create file");

        let mut bad_archive = store.config().archive.clone();
        bad_archive.root_dir = file_as_dir.to_string_lossy().into_owned();
        let err = store
            .update_general(GeneralConfigPatch {
                archive: Some(bad_archive),
                ..GeneralConfigPatch::default()
            })
            .expect_err("file root_dir must fail");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        let mut bad_tpl = store.config().archive.clone();
        bad_tpl.filename_template = ":::*.md".to_string();
        let err = store
            .update_general(GeneralConfigPatch {
                archive: Some(bad_tpl),
                ..GeneralConfigPatch::default()
            })
            .expect_err("dot-md-only filename template must fail");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        let mut empty_dir = store.config().archive.clone();
        empty_dir.root_dir = "   ".to_string();
        let err = store
            .update_general(GeneralConfigPatch {
                archive: Some(empty_dir),
                ..GeneralConfigPatch::default()
            })
            .expect_err("empty root_dir must fail");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        store
            .update_general(GeneralConfigPatch {
                theme: Some(ThemeMode::Dark),
                selection_paused: Some(true),
                blacklist: Some(vec![" Chrome.EXE ".to_string(), "".to_string()]),
                ..GeneralConfigPatch::default()
            })
            .expect("valid patch");
        assert_eq!(store.config().theme, ThemeMode::Dark);
        assert!(store.config().selection_paused);
        assert_eq!(store.config().blacklist, vec!["chrome.exe".to_string()]);
    }

    #[test]
    fn edit_profile_with_new_key_reencrypts_and_serde_casing_matches_contract() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");
        let id = store
            .save_api_profile(sample_profile_input(None, Some("sk-1111111111aaaa")))
            .expect("save");
        store
            .save_api_profile(sample_profile_input(Some(id), Some("sk-9999999999zzzz")))
            .expect("re-encrypt");
        let view = store.to_view(true);
        assert!(view.autostart_enabled);
        assert_eq!(
            view.api_profiles[0].key_mask.as_deref(),
            Some("sk-****zzzz")
        );

        let err_json = serde_json::to_value(AppError::new(ErrorCode::KeyDecryptFailed, "失败"))
            .expect("serialize error");
        assert_eq!(err_json["code"], "KEY_DECRYPT_FAILED");
        assert_eq!(err_json["detail"], serde_json::Value::Null);
        assert_eq!(
            serde_json::to_value(LlmProtocol::OpenaiCompat).expect("protocol"),
            "openai_compat"
        );
        assert_eq!(
            serde_json::to_value(ResetScope::ArchiveTemplate).expect("scope"),
            "archive_template"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_dpapi_roundtrip_and_invalid_ciphertext_handling() {
        let cipher = WindowsDpapiCipher;
        let secret = "sk-dpapi-test-secret-9876";
        let encrypted = cipher.encrypt(secret).expect("dpapi encrypt");
        assert!(!encrypted.contains(secret));
        let decrypted = cipher.decrypt(&encrypted).expect("dpapi decrypt");
        assert_eq!(decrypted, secret);

        let err = cipher.decrypt("!!!not-base64!!!").expect_err("must fail");
        assert_eq!(err.code, ErrorCode::KeyDecryptFailed);
        assert!(!err.detail.unwrap_or_default().contains(secret));
    }

    #[test]
    fn validate_filename_template_matches_archive_sanitizer() {
        for invalid in ["..md", ".:.md", ". .md", ". .", "NUL.md"] {
            let err = validate_filename_template(invalid)
                .expect_err(&format!("must reject template '{invalid}'"));
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }
        assert!(validate_filename_template("{{date}}.md").is_ok());
    }

    #[test]
    fn update_general_validates_archive_ancestor_writability_and_trims_root_dir() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");

        let existing_file = root.path().join("existing.txt");
        fs::write(&existing_file, b"x").expect("create file");
        let mut under_file = store.config().archive.clone();
        under_file.root_dir = existing_file.join("notes").to_string_lossy().into_owned();
        let err = store
            .update_general(GeneralConfigPatch {
                archive: Some(under_file),
                ..GeneralConfigPatch::default()
            })
            .expect_err("file ancestor must fail");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        let missing_root = find_nonexistent_root_path();
        let mut no_ancestor = store.config().archive.clone();
        no_ancestor.root_dir = missing_root.to_string_lossy().into_owned();
        let err = store
            .update_general(GeneralConfigPatch {
                archive: Some(no_ancestor),
                ..GeneralConfigPatch::default()
            })
            .expect_err("missing drive/root must fail");
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        let probe_parent = TempDir::new().expect("create probe parent");
        let nested_target = probe_parent.path().join("notes").join("daily");
        let expected_trimmed = nested_target.to_string_lossy().into_owned();
        let mut valid_archive = store.config().archive.clone();
        valid_archive.root_dir = format!("  {expected_trimmed}  ");
        store
            .update_general(GeneralConfigPatch {
                archive: Some(valid_archive),
                ..GeneralConfigPatch::default()
            })
            .expect("valid writable ancestor must succeed");

        assert_eq!(store.config().archive.root_dir, expected_trimmed);
        assert!(!probe_parent.path().join("notes").exists());
        let leftover: Vec<_> = fs::read_dir(probe_parent.path())
            .expect("read probe parent")
            .collect();
        assert!(leftover.is_empty(), "must not leave probe file or subdirs");
    }

    #[test]
    fn resolves_saved_and_draft_llm_profiles_persists_pet_position_and_redacts_input_debug() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load");
        let secret = "sk-draft-secret-9999";
        let input = sample_profile_input(None, Some(secret));
        assert!(!format!("{input:?}").contains(secret));
        assert!(format!("{input:?}").contains("[REDACTED]"));

        let id = store.save_api_profile(input).expect("save profile");
        let resolved = store.resolve_llm_profile(&id).expect("resolve saved");
        assert_eq!(resolved.api_key.as_deref(), Some(secret));

        let mut keep_draft = sample_profile_input(Some(id.clone()), None);
        keep_draft.model = "deepseek-reasoner".to_string();
        let kept = store
            .resolve_draft_llm_profile(&keep_draft)
            .expect("resolve draft keeping key");
        assert_eq!(kept.model, "deepseek-reasoner");
        assert_eq!(kept.api_key.as_deref(), Some(secret));

        let clear_draft = sample_profile_input(Some(id), Some(""));
        let cleared = store
            .resolve_draft_llm_profile(&clear_draft)
            .expect("resolve draft clearing key");
        assert_eq!(cleared.api_key, None);

        store
            .set_pet_position(PetPosition { x: 1800, y: 900 })
            .expect("save pet pos");
        assert_eq!(
            store.config().pet_position,
            Some(PetPosition { x: 1800, y: 900 })
        );
        store.set_active_pet_id("tv").expect("set active pet");
        assert_eq!(store.config().active_pet_id, "tv");
    }

    #[test]
    fn supports_white_theme_backward_compat_config_and_model_fetch_draft() {
        let root = TempDir::new().expect("create temp root");
        let paths = temp_runtime_paths(&root);
        fs::create_dir_all(&paths.data_dir).expect("create data_dir");

        // Legacy v0.1.0 JSON without `thinkingDepth`, `replyStyle`, or `customReplyStylePrompt`.
        let legacy_json = serde_json::json!({
            "version": 1,
            "theme": "white",
            "activePetId": "octo",
            "petPosition": null,
            "selectionPaused": false,
            "blacklist": [],
            "apiProfiles": [{
                "id": "p1",
                "name": "Legacy",
                "protocol": "openai_compat",
                "baseUrl": "https://api.example.com/v1",
                "model": "gpt-4o-mini",
                "encryptedApiKey": "enc:cba",
                "keyMask": "ab****c",
                "temperature": null,
                "maxTokens": null,
                "topP": null,
                "timeoutSec": 60,
                "extraParamsJson": null
            }],
            "actions": [],
            "archive": {
                "rootDir": paths.data_dir.join("notes").to_string_lossy(),
                "filenameTemplate": "{{date}}.md",
                "contentTemplate": "> {{quote}}",
                "annotationProfileId": null,
                "annotationPrompt": "hint"
            }
        });
        fs::write(
            paths.data_dir.join(CONFIG_FILE_NAME),
            serde_json::to_vec_pretty(&legacy_json).expect("serialize legacy"),
        )
        .expect("write legacy config");

        let mut store = ConfigStore::load(paths, MockCipher::ok()).expect("load legacy config");
        assert_eq!(store.config().theme, ThemeMode::White);
        assert_eq!(store.config().reply_style, DEFAULT_REPLY_STYLE);
        assert_eq!(
            store.config().api_profiles[0].thinking_depth,
            ThinkingDepth::Off
        );

        store
            .update_general(GeneralConfigPatch {
                reply_style: Some("analogy".to_string()),
                custom_reply_style_prompt: Some("多举生活中的例子".to_string()),
                ..GeneralConfigPatch::default()
            })
            .expect("update reply style");
        assert_eq!(store.config().reply_style, "analogy");
        assert_eq!(store.config().custom_reply_style_prompt, "多举生活中的例子");

        let mut blank_model_draft = sample_profile_input(Some("p1".to_string()), None);
        blank_model_draft.name = "".to_string();
        blank_model_draft.model = "".to_string();
        let resolved = store
            .resolve_draft_for_models(&blank_model_draft)
            .expect("resolve draft for models");
        assert_eq!(resolved.api_key.as_deref(), Some("abc"));

        let id1 = store
            .save_api_profile(sample_profile_input(None, Some("sk-11111111")))
            .expect("save first profile");
        let id2 = store
            .save_api_profile(sample_profile_input(None, Some("sk-22222222")))
            .expect("save second profile");
        assert_eq!(store.config().default_profile_id.as_deref(), Some(id1.as_str()));

        store
            .update_general(GeneralConfigPatch {
                default_profile_id: Some(id2.clone()),
                ..GeneralConfigPatch::default()
            })
            .expect("switch default profile");
        assert_eq!(store.config().default_profile_id.as_deref(), Some(id2.as_str()));

        store.delete_api_profile(&id2).expect("delete default profile");
        assert_eq!(store.config().default_profile_id.as_deref(), Some("p1"));
    }

    #[test]
    fn migrates_legacy_translate_prompt_preserving_custom_edits() {
        let root_fresh = TempDir::new().expect("create fresh temp root");
        let fresh_paths = temp_runtime_paths(&root_fresh);
        let fresh_store =
            ConfigStore::load(fresh_paths, MockCipher::ok()).expect("load fresh defaults");
        let fresh_translate = fresh_store
            .config()
            .actions
            .iter()
            .find(|a| a.id == "translate")
            .expect("translate action present");
        assert_eq!(
            fresh_translate.system_prompt.as_deref(),
            Some(DEFAULT_TRANSLATE_PROMPT)
        );

        let root_legacy = TempDir::new().expect("create legacy temp root");
        let legacy_paths = temp_runtime_paths(&root_legacy);
        let mut legacy_cfg = default_config(&legacy_paths.data_dir);
        legacy_cfg.actions[1].system_prompt = Some(LEGACY_DEFAULT_TRANSLATE_PROMPT.to_string());
        write_config_atomic(&legacy_paths.data_dir, &legacy_cfg).expect("write legacy config");

        let migrated_store =
            ConfigStore::load(legacy_paths.clone(), MockCipher::ok()).expect("migrate legacy");
        let migrated_translate = migrated_store
            .config()
            .actions
            .iter()
            .find(|a| a.id == "translate")
            .expect("migrated translate action");
        assert_eq!(
            migrated_translate.system_prompt.as_deref(),
            Some(DEFAULT_TRANSLATE_PROMPT)
        );

        let reloaded_raw =
            fs::read_to_string(legacy_paths.data_dir.join(CONFIG_FILE_NAME)).expect("read saved");
        assert!(reloaded_raw.contains(DEFAULT_TRANSLATE_PROMPT));
        assert!(!reloaded_raw.contains(LEGACY_DEFAULT_TRANSLATE_PROMPT));

        let custom_prompt = "仅保留用户自定义的翻译提示词";
        let root_custom = TempDir::new().expect("create custom temp root");
        let custom_paths = temp_runtime_paths(&root_custom);
        let mut custom_cfg = default_config(&custom_paths.data_dir);
        custom_cfg.actions[1].system_prompt = Some(custom_prompt.to_string());
        write_config_atomic(&custom_paths.data_dir, &custom_cfg).expect("write custom config");

        let custom_store =
            ConfigStore::load(custom_paths, MockCipher::ok()).expect("load custom config");
        let custom_translate = custom_store
            .config()
            .actions
            .iter()
            .find(|a| a.id == "translate")
            .expect("custom translate action");
        assert_eq!(
            custom_translate.system_prompt.as_deref(),
            Some(custom_prompt)
        );
    }

    fn find_nonexistent_root_path() -> PathBuf {
        for letter in (b'A'..=b'Z').rev() {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if !root.exists() {
                return root.join("selask-missing-notes");
            }
        }
        PathBuf::from(r"\\?\nonexistent-selask-root\notes")
    }
}
