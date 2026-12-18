//! @brief Built-in desktop pet metadata, custom pet pack loader, and asset protocol.

pub mod loader;
pub mod protocol;

use serde::{Deserialize, Serialize};

pub use loader::{delete_custom_pet, export_pet_template, import_pet_pack, list_all_pets};
pub use protocol::{
    build_pet_asset_url, resolve_pet_asset, ResolvedAsset, HTTP_FORBIDDEN, HTTP_NOT_FOUND,
    PET_PROTOCOL_SCHEME, PET_URL_PREFIX,
};

/// @brief Default animation frame rate for desktop pets.
pub const DEFAULT_PET_FPS: u8 = 5;
/// @brief Minimum allowed animation frame rate for custom pet packs.
pub const MIN_PET_FPS: u8 = 1;
/// @brief Maximum allowed animation frame rate for custom pet packs.
pub const MAX_PET_FPS: u8 = 30;
/// @brief Maximum allowed character count for a pet display name.
pub const MAX_PET_NAME_CHARS: usize = 40;
/// @brief Maximum allowed byte size per custom pet frame asset (512 KiB).
pub const MAX_PET_ASSET_BYTES: u64 = 512 * 1024;
/// @brief Manifest filename inside a pet pack directory.
pub const PET_MANIFEST_FILE_NAME: &str = "pet.json";
/// @brief Identifier prefix assigned to all imported custom pets.
pub const CUSTOM_PET_ID_PREFIX: &str = "custom_";
/// @brief Fallback ASCII slug used when a pet name contains no ASCII alphanumeric characters.
pub const FALLBACK_PET_SLUG: &str = "pet";

const BUILTIN_PET_DEFS: &[(&str, &str)] = &[
    ("octo", "像素小章鱼"),
    ("ghost", "像素小幽灵"),
    ("mug", "像素小咖啡杯"),
    ("tv", "极简迷你小电视"),
    ("cloud", "像素小云朵"),
    ("memo", "像素小台灯"),
];

/// @brief Per-state animation frame list (`idle`/`thinking`/`happy`/`error`/`sleep` + optional `hover`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetFrames {
    pub idle: Vec<String>,
    pub thinking: Vec<String>,
    pub happy: Vec<String>,
    pub error: Vec<String>,
    pub sleep: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hover: Vec<String>,
}

/// @brief Frontend-facing desktop pet descriptor shared over Tauri IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetSummary {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub frames: PetFrames,
    pub fps: u8,
}

/// @brief Return metadata for the six built-in pixel desktop pets.
pub fn builtin_pets() -> Vec<PetSummary> {
    BUILTIN_PET_DEFS
        .iter()
        .map(|(id, name)| PetSummary {
            id: (*id).to_string(),
            name: (*name).to_string(),
            builtin: true,
            frames: PetFrames::default(),
            fps: DEFAULT_PET_FPS,
        })
        .collect()
}

/// @brief Check whether `pet_id` matches one of the six built-in desktop pets.
pub fn is_builtin_pet_id(pet_id: &str) -> bool {
    BUILTIN_PET_DEFS.iter().any(|(id, _)| *id == pet_id)
}
