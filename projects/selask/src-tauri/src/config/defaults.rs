//! @brief Default configuration values, built-in actions, and Markdown archive templates.

use std::path::Path;

use crate::config::model::{ActionItem, ActionKind, ArchiveConfig, StoredAppConfig, ThemeMode};

/// @brief Current configuration schema version.
pub const CONFIG_VERSION: u32 = 1;
/// @brief Default active desktop pet identifier.
pub const DEFAULT_ACTIVE_PET_ID: &str = "octo";
/// @brief Default subdirectory under `data_dir` used for archived Markdown notes.
pub const DEFAULT_NOTES_DIR_NAME: &str = "notes";
/// @brief Default LLM request timeout in seconds.
pub const DEFAULT_TIMEOUT_SEC: u32 = 60;
/// @brief Minimum allowed LLM request timeout in seconds.
pub const MIN_TIMEOUT_SEC: u32 = 5;
/// @brief Maximum allowed LLM request timeout in seconds.
pub const MAX_TIMEOUT_SEC: u32 = 300;
/// @brief Required placeholder inside search action URL templates.
pub const SEARCH_QUERY_PLACEHOLDER: &str = "{{query}}";
/// @brief Default web search URL template.
pub const DEFAULT_SEARCH_URL_TEMPLATE: &str = "https://www.google.com/search?q={{query}}";
/// @brief Default reply style preset applied to AI actions.
pub const DEFAULT_REPLY_STYLE: &str = "concise";
/// @brief Default archive filename template.
pub const DEFAULT_ARCHIVE_FILENAME_TEMPLATE: &str = "{{date}}.md";
/// @brief Legacy bidirectional default prompt for the built-in `translate` action (migrated on load).
pub const LEGACY_DEFAULT_TRANSLATE_PROMPT: &str =
    "请将用户选中的文本自然准确地翻译为中文；若原文为中文则翻译为地道英文。";
/// @brief Default system prompt for the built-in `translate` action.
pub const DEFAULT_TRANSLATE_PROMPT: &str = "请将用户选中的文本自然准确地翻译为简体中文。";

/// @brief Whitelisted Lucide icon names allowed for action bar items.
pub const ALLOWED_ACTION_ICONS: &[&str] = &[
    "search",
    "languages",
    "sparkles",
    "align-left",
    "save",
    "globe",
    "wand-2",
    "book-open",
    "code-2",
    "bookmark",
    "message-square",
    "file-text",
];

/// @brief Default Markdown template for archived notes (zero Emoji).
pub const DEFAULT_ARCHIVE_CONTENT_TEMPLATE: &str = "\
## {{saved_at}} · {{action_name}}

- **来源**：{{source_title}}（{{source_app}}）{{source_url}}
- **时间**：{{date}} {{time}}

### 引用原文

> {{quote}}

### AI 注解

{{ai_note}}

### 追问记录

{{qa}}

### 个人感悟

{{reflection}}

---
";

/// @brief Default system prompt used when generating quick-archive annotations.
pub const DEFAULT_ANNOTATION_PROMPT: &str =
    "请用简洁中文为选中的内容生成核心要点注解，并附 2 到 4 个主题标签（如 #标签），不要使用 Emoji。";

/// @brief Build the default five built-in selection actions.
pub fn default_actions() -> Vec<ActionItem> {
    vec![
        ActionItem {
            id: "search".to_string(),
            name: "搜索".to_string(),
            icon: "search".to_string(),
            kind: ActionKind::Search,
            builtin: true,
            enabled: true,
            order: 0,
            profile_id: None,
            system_prompt: None,
            user_prompt_template: None,
            url_template: Some(DEFAULT_SEARCH_URL_TEMPLATE.to_string()),
        },
        build_default_ai_action(
            "translate",
            "翻译",
            "languages",
            1,
            DEFAULT_TRANSLATE_PROMPT,
        ),
        build_default_ai_action(
            "explain",
            "解释",
            "sparkles",
            2,
            "请用清晰易懂的中文解释用户选中的概念或句子，必要时给出简短例子。",
        ),
        build_default_ai_action(
            "summarize",
            "总结",
            "align-left",
            3,
            "请提炼用户选中文本的核心观点，以简洁中文要点列表输出。",
        ),
        ActionItem {
            id: "archive".to_string(),
            name: "归档".to_string(),
            icon: "save".to_string(),
            kind: ActionKind::Archive,
            builtin: true,
            enabled: true,
            order: 4,
            profile_id: None,
            system_prompt: None,
            user_prompt_template: None,
            url_template: None,
        },
    ]
}

fn build_default_ai_action(
    id: &str,
    name: &str,
    icon: &str,
    order: u32,
    system_prompt: &str,
) -> ActionItem {
    ActionItem {
        id: id.to_string(),
        name: name.to_string(),
        icon: icon.to_string(),
        kind: ActionKind::Ai,
        builtin: true,
        enabled: true,
        order,
        profile_id: None,
        system_prompt: Some(system_prompt.to_string()),
        user_prompt_template: Some("{{text}}".to_string()),
        url_template: None,
    }
}

/// @brief Build the default archive configuration rooted inside `data_dir`.
pub fn default_archive_config(data_dir: &Path) -> ArchiveConfig {
    ArchiveConfig {
        root_dir: data_dir
            .join(DEFAULT_NOTES_DIR_NAME)
            .to_string_lossy()
            .into_owned(),
        filename_template: DEFAULT_ARCHIVE_FILENAME_TEMPLATE.to_string(),
        content_template: DEFAULT_ARCHIVE_CONTENT_TEMPLATE.to_string(),
        annotation_profile_id: None,
        annotation_prompt: DEFAULT_ANNOTATION_PROMPT.to_string(),
    }
}

/// @brief Build a fresh default `StoredAppConfig` for the given data directory.
pub fn default_config(data_dir: &Path) -> StoredAppConfig {
    StoredAppConfig {
        version: CONFIG_VERSION,
        theme: ThemeMode::Light,
        active_pet_id: DEFAULT_ACTIVE_PET_ID.to_string(),
        default_profile_id: None,
        pet_position: None,
        selection_paused: false,
        blacklist: Vec::new(),
        api_profiles: Vec::new(),
        actions: default_actions(),
        archive: default_archive_config(data_dir),
        reply_style: DEFAULT_REPLY_STYLE.to_string(),
        custom_reply_style_prompt: String::new(),
    }
}
