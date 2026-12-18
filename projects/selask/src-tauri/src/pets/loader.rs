//! @brief Custom pet pack import, validation, listing, and deletion.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, ErrorCode};
use crate::pets::protocol::{
    build_pet_asset_url, is_safe_single_segment, mime_type_for_extension,
};
use crate::pets::{
    builtin_pets, is_builtin_pet_id, PetFrames, PetSummary, CUSTOM_PET_ID_PREFIX,
    DEFAULT_PET_FPS, FALLBACK_PET_SLUG, MAX_PET_ASSET_BYTES, MAX_PET_FPS, MAX_PET_NAME_CHARS,
    MIN_PET_FPS, PET_MANIFEST_FILE_NAME,
};

const PET_ID_RAND_LEN: usize = 4;
const MAX_PET_SLUG_LEN: usize = 24;
const MAX_PET_ID_ATTEMPTS: usize = 32;

#[derive(Debug, Deserialize)]
struct RawPetManifest {
    name: String,
    fps: Option<u8>,
    states: RawPetStates,
}

#[derive(Debug, Deserialize)]
struct RawPetStates {
    #[serde(default)]
    idle: Option<Vec<String>>,
    #[serde(default)]
    thinking: Option<Vec<String>>,
    #[serde(default)]
    happy: Option<Vec<String>>,
    #[serde(default)]
    error: Option<Vec<String>>,
    #[serde(default)]
    sleep: Option<Vec<String>>,
    #[serde(default)]
    hover: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredPetManifest {
    name: String,
    fps: u8,
    states: PetFrames,
}

struct ValidatedFrame {
    src: PathBuf,
    ext: String,
}

struct ValidatedStates {
    idle: Vec<ValidatedFrame>,
    thinking: Vec<ValidatedFrame>,
    happy: Vec<ValidatedFrame>,
    error: Vec<ValidatedFrame>,
    sleep: Vec<ValidatedFrame>,
    hover: Vec<ValidatedFrame>,
}

/// @brief Import a custom pet pack from a `pet.json` file or directory into `pets_dir`.
pub fn import_pet_pack(source_path: &Path, pets_dir: &Path) -> Result<PetSummary, AppError> {
    let (canon_manifest_dir, raw) = read_raw_manifest(source_path)?;
    let (name, fps) = validate_manifest_meta(&raw)?;
    let validated = validate_all_states(&canon_manifest_dir, raw.states)?;

    let (pet_id, target_dir) = allocate_pet_dir(pets_dir, &name)?;
    let write_result = write_imported_pack(&target_dir, &name, fps, &validated);
    let stored_frames = match write_result {
        Ok(frames) => frames,
        Err(err) => {
            if let Err(rm_err) = fs::remove_dir_all(&target_dir) {
                crate::log_warn!(
                    "pets",
                    "failed to cleanup partial pet dir {pet_id}: {rm_err}"
                );
            }
            return Err(err);
        }
    };

    Ok(PetSummary {
        frames: frames_to_urls(&pet_id, &stored_frames),
        id: pet_id,
        name,
        builtin: false,
        fps,
    })
}

/// @brief List the six built-in pets followed by all valid imported custom pets in `pets_dir`.
pub fn list_all_pets(pets_dir: &Path) -> Vec<PetSummary> {
    let mut pets = builtin_pets();
    let entries = match fs::read_dir(pets_dir) {
        Ok(read_dir) => read_dir,
        Err(err) if err.kind() == ErrorKind::NotFound => return pets,
        Err(err) => {
            crate::log_warn!("pets", "failed to scan pets directory: {err}");
            return pets;
        }
    };

    let mut custom_ids: Vec<(String, PathBuf)> = entries
        .filter_map(|entry_res| match entry_res {
            Ok(entry) => {
                let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                let pet_id = entry.file_name().to_str()?.to_string();
                if is_dir && pet_id.starts_with(CUSTOM_PET_ID_PREFIX) && is_safe_single_segment(&pet_id) {
                    Some((pet_id, entry.path()))
                } else {
                    None
                }
            }
            Err(err) => {
                crate::log_warn!("pets", "failed to read pets directory entry: {err}");
                None
            }
        })
        .collect();
    custom_ids.sort_by(|left, right| left.0.cmp(&right.0));

    for (pet_id, dir_path) in custom_ids {
        match load_custom_pet(&pet_id, &dir_path) {
            Ok(summary) => pets.push(summary),
            Err(reason) => crate::log_warn!("pets", "skipping invalid custom pet {pet_id}: {reason}"),
        }
    }
    pets
}

/// @brief Delete an imported custom pet directory; rejects built-in IDs and traversal segments.
pub fn delete_custom_pet(pet_id: &str, pets_dir: &Path) -> Result<(), AppError> {
    if is_builtin_pet_id(pet_id) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "内置宠物不支持删除",
        ));
    }
    if !is_safe_single_segment(pet_id) {
        return Err(AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "宠物标识格式无效",
            format!("invalid pet id: {pet_id}"),
        ));
    }

    let canon_target = resolve_deletable_pet_dir(pet_id, pets_dir)?;
    fs::remove_dir_all(&canon_target).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "删除自定义宠物失败",
            format!("remove {pet_id}: {err}"),
        )
    })
}

fn resolve_deletable_pet_dir(pet_id: &str, pets_dir: &Path) -> Result<PathBuf, AppError> {
    let target_dir = pets_dir.join(pet_id);
    let sym_meta = match fs::symlink_metadata(&target_dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err(AppError::new(
                ErrorCode::PetNotFound,
                "未找到指定的自定义宠物",
            ));
        }
        Err(err) => {
            return Err(AppError::with_detail(
                ErrorCode::SystemError,
                "读取自定义宠物目录失败",
                format!("stat {pet_id}: {err}"),
            ));
        }
    };
    if sym_meta.file_type().is_symlink() || !sym_meta.is_dir() {
        return Err(AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "自定义宠物目录路径非法",
            format!("refusing to delete non-directory or symlink: {pet_id}"),
        ));
    }

    let canon_pets_dir = fs::canonicalize(pets_dir).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "无法定位宠物存储目录",
            format!("canonicalize pets dir: {err}"),
        )
    })?;
    let canon_target = fs::canonicalize(&target_dir).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "无法定位自定义宠物目录",
            format!("canonicalize {pet_id}: {err}"),
        )
    })?;
    if !canon_target.starts_with(&canon_pets_dir) || canon_target == canon_pets_dir {
        return Err(AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "自定义宠物目录路径非法",
            format!("target escapes pets dir: {pet_id}"),
        ));
    }
    Ok(canon_target)
}

fn load_custom_pet(pet_id: &str, dir_path: &Path) -> Result<PetSummary, String> {
    let raw_bytes = fs::read(dir_path.join(PET_MANIFEST_FILE_NAME))
        .map_err(|err| format!("read manifest error: {err}"))?;
    let manifest: StoredPetManifest =
        serde_json::from_slice(&raw_bytes).map_err(|err| format!("parse manifest error: {err}"))?;
    let (name, fps) = validate_name_and_fps(&manifest.name, manifest.fps)?;
    if manifest.states.idle.is_empty() {
        return Err("idle frames empty".to_string());
    }

    let idle = manifest.states.idle;
    let normalized = PetFrames {
        thinking: fallback_if_empty(manifest.states.thinking, &idle),
        happy: fallback_if_empty(manifest.states.happy, &idle),
        error: fallback_if_empty(manifest.states.error, &idle),
        sleep: fallback_if_empty(manifest.states.sleep, &idle),
        hover: fallback_if_empty(manifest.states.hover, &idle),
        idle,
    };
    let all_valid = normalized
        .idle
        .iter()
        .chain(&normalized.thinking)
        .chain(&normalized.happy)
        .chain(&normalized.error)
        .chain(&normalized.sleep)
        .chain(&normalized.hover)
        .all(|file_name| is_safe_flat_filename(file_name));
    if !all_valid {
        return Err("contains unsafe frame filename".to_string());
    }

    Ok(PetSummary {
        frames: frames_to_urls(pet_id, &normalized),
        id: pet_id.to_string(),
        name,
        builtin: false,
        fps,
    })
}

fn validate_name_and_fps(raw_name: &str, fps: u8) -> Result<(String, u8), String> {
    let name = raw_name.trim().to_string();
    let name_len = name.chars().count();
    if name_len == 0 || name_len > MAX_PET_NAME_CHARS {
        return Err(format!("invalid name length {name_len}"));
    }
    if !(MIN_PET_FPS..=MAX_PET_FPS).contains(&fps) {
        return Err(format!("invalid fps {fps}"));
    }
    Ok((name, fps))
}

fn is_safe_flat_filename(file_name: &str) -> bool {
    if !is_safe_single_segment(file_name) {
        return false;
    }
    Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(mime_type_for_extension)
        .is_some()
}

fn read_raw_manifest(source_path: &Path) -> Result<(PathBuf, RawPetManifest), AppError> {
    let manifest_path = if source_path.is_dir() {
        source_path.join(PET_MANIFEST_FILE_NAME)
    } else {
        source_path.to_path_buf()
    };
    let manifest_dir = manifest_path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_manifest_dir = fs::canonicalize(manifest_dir)
        .map_err(|err| invalid_pack("无法定位宠物清单目录", format!("canonicalize dir: {err}")))?;
    let raw_bytes = fs::read(&manifest_path)
        .map_err(|err| invalid_pack("无法读取宠物清单文件", format!("read manifest: {err}")))?;
    let raw = serde_json::from_slice::<RawPetManifest>(&raw_bytes)
        .map_err(|err| invalid_pack("宠物清单 JSON 格式无效", format!("parse manifest: {err}")))?;
    Ok((canon_manifest_dir, raw))
}

fn validate_manifest_meta(raw: &RawPetManifest) -> Result<(String, u8), AppError> {
    let fps = raw.fps.unwrap_or(DEFAULT_PET_FPS);
    validate_name_and_fps(&raw.name, fps).map_err(|detail| {
        if detail.starts_with("invalid name") {
            invalid_pack("宠物名称不能为空且不能超过 40 个字符", detail)
        } else {
            invalid_pack("宠物帧率必须在 1 到 30 之间", detail)
        }
    })
}

fn validate_all_states(
    canon_manifest_dir: &Path,
    states: RawPetStates,
) -> Result<ValidatedStates, AppError> {
    let idle = validate_state_frames(canon_manifest_dir, states.idle.unwrap_or_default())?;
    if idle.is_empty() {
        return Err(invalid_pack(
            "宠物清单必须包含至少一帧 idle 图像",
            "states.idle is empty",
        ));
    }
    Ok(ValidatedStates {
        idle,
        thinking: validate_state_frames(canon_manifest_dir, states.thinking.unwrap_or_default())?,
        happy: validate_state_frames(canon_manifest_dir, states.happy.unwrap_or_default())?,
        error: validate_state_frames(canon_manifest_dir, states.error.unwrap_or_default())?,
        sleep: validate_state_frames(canon_manifest_dir, states.sleep.unwrap_or_default())?,
        hover: validate_state_frames(canon_manifest_dir, states.hover.unwrap_or_default())?,
    })
}

fn validate_state_frames(
    canon_manifest_dir: &Path,
    entries: Vec<String>,
) -> Result<Vec<ValidatedFrame>, AppError> {
    entries
        .iter()
        .map(|rel| validate_single_frame(canon_manifest_dir, rel))
        .collect()
}

fn validate_single_frame(
    canon_manifest_dir: &Path,
    rel_path: &str,
) -> Result<ValidatedFrame, AppError> {
    let candidate_rel = Path::new(rel_path);
    let has_unsafe_component = rel_path.is_empty()
        || rel_path.starts_with('/')
        || rel_path.starts_with('\\')
        || candidate_rel.is_absolute()
        || candidate_rel.components().any(|comp| {
            matches!(
                comp,
                Component::Prefix(_) | Component::RootDir | Component::ParentDir
            )
        });
    if has_unsafe_component {
        return Err(invalid_pack(
            "宠物帧路径不允许越界或使用绝对路径",
            format!("unsafe relative path: {rel_path}"),
        ));
    }

    let canon_src = fs::canonicalize(canon_manifest_dir.join(candidate_rel))
        .map_err(|err| invalid_pack("宠物帧文件不存在或无法访问", format!("{rel_path}: {err}")))?;
    if !canon_src.starts_with(canon_manifest_dir) {
        return Err(invalid_pack(
            "宠物帧路径超出宠物包目录范围",
            format!("escaped manifest dir: {rel_path}"),
        ));
    }
    let metadata = fs::metadata(&canon_src)
        .map_err(|err| invalid_pack("无法读取宠物帧文件信息", format!("{rel_path}: {err}")))?;
    if !metadata.is_file() {
        return Err(invalid_pack(
            "宠物帧路径必须指向普通文件",
            format!("not a file: {rel_path}"),
        ));
    }
    if metadata.len() > MAX_PET_ASSET_BYTES {
        return Err(invalid_pack(
            "单个宠物帧文件不能超过 512 KB",
            format!("{rel_path} size {} exceeds limit", metadata.len()),
        ));
    }
    let ext = extract_allowed_extension(&canon_src, candidate_rel, rel_path)?;
    Ok(ValidatedFrame { src: canon_src, ext })
}

fn extract_allowed_extension(
    canon_src: &Path,
    candidate_rel: &Path,
    rel_path: &str,
) -> Result<String, AppError> {
    let ext = canon_src
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| mime_type_for_extension(value).is_some())
        .ok_or_else(|| {
            invalid_pack(
                "仅支持 PNG、SVG、WEBP 格式的宠物帧文件",
                format!("disallowed extension: {rel_path}"),
            )
        })?;
    let rel_ext = candidate_rel
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    if rel_ext.as_deref() != Some(ext.as_str()) {
        return Err(invalid_pack(
            "宠物帧文件扩展名与实际目标不一致",
            format!("extension mismatch: {rel_path}"),
        ));
    }
    Ok(ext)
}

fn write_imported_pack(
    target_dir: &Path,
    name: &str,
    fps: u8,
    validated: &ValidatedStates,
) -> Result<PetFrames, AppError> {
    let idle = copy_state_frames(target_dir, "idle", &validated.idle)?;
    let stored_frames = PetFrames {
        thinking: fallback_if_empty(
            copy_state_frames(target_dir, "thinking", &validated.thinking)?,
            &idle,
        ),
        happy: fallback_if_empty(copy_state_frames(target_dir, "happy", &validated.happy)?, &idle),
        error: fallback_if_empty(copy_state_frames(target_dir, "error", &validated.error)?, &idle),
        sleep: fallback_if_empty(copy_state_frames(target_dir, "sleep", &validated.sleep)?, &idle),
        hover: fallback_if_empty(copy_state_frames(target_dir, "hover", &validated.hover)?, &idle),
        idle,
    };

    let stored = StoredPetManifest {
        name: name.to_string(),
        fps,
        states: stored_frames,
    };
    let json_bytes = serde_json::to_vec_pretty(&stored)
        .map_err(|err| invalid_pack("序列化宠物清单失败", format!("serialize manifest: {err}")))?;
    fs::write(target_dir.join(PET_MANIFEST_FILE_NAME), json_bytes)
        .map_err(|err| invalid_pack("写入宠物清单失败", format!("write manifest: {err}")))?;
    Ok(stored.states)
}

fn copy_state_frames(
    target_dir: &Path,
    state_name: &str,
    frames: &[ValidatedFrame],
) -> Result<Vec<String>, AppError> {
    let mut names = Vec::with_capacity(frames.len());
    for (idx, frame) in frames.iter().enumerate() {
        let file_name = format!("{state_name}_{idx}.{}", frame.ext);
        fs::copy(&frame.src, target_dir.join(&file_name)).map_err(|err| {
            invalid_pack("复制宠物帧文件失败", format!("copy {file_name}: {err}"))
        })?;
        names.push(file_name);
    }
    Ok(names)
}

fn fallback_if_empty(frames: Vec<String>, idle: &[String]) -> Vec<String> {
    if frames.is_empty() {
        idle.to_vec()
    } else {
        frames
    }
}

fn allocate_pet_dir(pets_dir: &Path, name: &str) -> Result<(String, PathBuf), AppError> {
    fs::create_dir_all(pets_dir)
        .map_err(|err| invalid_pack("无法创建宠物存储目录", format!("create pets dir: {err}")))?;
    let slug = build_pet_slug(name);
    for _ in 0..MAX_PET_ID_ATTEMPTS {
        let uuid = Uuid::new_v4().simple().to_string();
        let rand4 = &uuid[..PET_ID_RAND_LEN];
        let pet_id = format!("{CUSTOM_PET_ID_PREFIX}{slug}_{rand4}");
        let target_dir = pets_dir.join(&pet_id);
        match fs::create_dir(&target_dir) {
            Ok(()) => return Ok((pet_id, target_dir)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(invalid_pack(
                    "无法创建宠物目标目录",
                    format!("create dir {pet_id}: {err}"),
                ));
            }
        }
    }
    Err(invalid_pack("生成唯一宠物标识失败", "exceeded max pet id retries"))
}

fn build_pet_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in name.chars() {
        if slug.len() >= MAX_PET_SLUG_LEN {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if matches!(ch, '_' | '-' | ' ') && !slug.is_empty() && !prev_underscore {
            slug.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        FALLBACK_PET_SLUG.to_string()
    } else {
        trimmed.to_string()
    }
}

fn frames_to_urls(pet_id: &str, frames: &PetFrames) -> PetFrames {
    let map_list = |items: &[String]| {
        items
            .iter()
            .map(|file| build_pet_asset_url(pet_id, file))
            .collect()
    };
    PetFrames {
        idle: map_list(&frames.idle),
        thinking: map_list(&frames.thinking),
        happy: map_list(&frames.happy),
        error: map_list(&frames.error),
        sleep: map_list(&frames.sleep),
        hover: map_list(&frames.hover),
    }
}

/// @brief Export an editable custom pet pack template folder with manifest, sample SVGs, and spec doc.
pub fn export_pet_template(target_parent_dir: &Path) -> Result<PathBuf, AppError> {
    if !target_parent_dir.is_dir() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "请选择有效的导出目录",
        ));
    }
    let out_dir = target_parent_dir.join("selask-pet-template");
    fs::create_dir_all(&out_dir).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "创建宠物模板目录失败",
            format!("create template dir: {err}"),
        )
    })?;

    let manifest = serde_json::json!({
        "name": "我的像素宠物",
        "fps": 5,
        "states": {
            "idle": ["idle_0.svg"],
            "hover": ["hover_0.svg"],
            "thinking": ["thinking_0.svg"],
            "happy": ["happy_0.svg"],
            "error": ["error_0.svg"],
            "sleep": ["sleep_0.svg"]
        }
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "序列化模板清单失败",
            format!("serialize template manifest: {err}"),
        )
    })?;
    fs::write(out_dir.join(PET_MANIFEST_FILE_NAME), manifest_bytes).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "写入 pet.json 失败",
            format!("write template pet.json: {err}"),
        )
    })?;

    let sample_svgs: &[(&str, &str)] = &[
        ("idle_0.svg", template_svg("#5B5CE6", "#FFFFFF", false)),
        ("hover_0.svg", template_svg("#F4978E", "#FFF5F4", true)),
        ("thinking_0.svg", template_svg("#3B82F6", "#EFF6FF", false)),
        ("happy_0.svg", template_svg("#10B981", "#ECFDF5", true)),
        ("error_0.svg", template_svg("#EF4444", "#FEF2F2", false)),
        ("sleep_0.svg", template_svg("#94A3B8", "#F1F5F9", false)),
    ];
    for (file_name, content) in sample_svgs {
        fs::write(out_dir.join(file_name), content.as_bytes()).map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "写入模板示例图像失败",
                format!("write {file_name}: {err}"),
            )
        })?;
    }

    let guide = concat!(
        "# SelAsk 自定义宠物包制作规范\n\n",
        "1. 目录要求：在同级目录放置 `pet.json` 与对应图片文件。\n",
        "2. 清单字段：\n",
        "   - `name`（必填）：宠物展示名称，1~40 个字符。\n",
        "   - `fps`（可选）：多帧动画播放帧率，整数 `1..=30`，默认 `5`。\n",
        "   - `states.idle`（必填）：至少 1 张图像，作为其余缺省态的回退图像。\n",
        "   - `states.hover`（可选）：鼠标悬浮在宠物上时展示的图像（不填则保持 `idle`）。\n",
        "   - `states.thinking` / `happy` / `error` / `sleep`（均可选）：对应思考、归档开心、报错、暂停睡眠状态。\n",
        "3. 图像限制：\n",
        "   - 支持 `.png`、`.svg`、`.webp`（推荐使用 16×16 或正方形透明底图像，视觉更佳）。\n",
        "   - 单个图像文件不超过 512 KB。\n",
        "   - 路径必须位于当前宠物包目录内部，不支持 `..` 或绝对路径。\n",
        "4. 导入方式：在 SelAsk「设置 -> 外观 -> 自定义宠物」点击「导入」，选择修改后的 `pet.json` 即可。\n",
    );
    fs::write(out_dir.join("宠物包制作规范.md"), guide.as_bytes()).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "写入宠物包制作规范失败",
            format!("write pet spec guide: {err}"),
        )
    })?;

    Ok(out_dir)
}

fn template_svg(body_color: &str, cheek_color: &str, blush: bool) -> &'static str {
    match (body_color, cheek_color, blush) {
        ("#F4978E", _, true) => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"4\" y=\"2\" width=\"8\" height=\"10\" fill=\"#F4978E\"/>",
            "<rect x=\"3\" y=\"4\" width=\"10\" height=\"7\" fill=\"#F4978E\"/>",
            "<rect x=\"5\" y=\"6\" width=\"1\" height=\"2\" fill=\"#2E2C29\"/>",
            "<rect x=\"10\" y=\"6\" width=\"1\" height=\"2\" fill=\"#2E2C29\"/>",
            "<rect x=\"4\" y=\"8\" width=\"2\" height=\"1\" fill=\"#FFF5F4\"/>",
            "<rect x=\"10\" y=\"8\" width=\"2\" height=\"1\" fill=\"#FFF5F4\"/>",
            "<rect x=\"7\" y=\"9\" width=\"2\" height=\"1\" fill=\"#2E2C29\"/>",
            "</svg>"
        ),
        ("#3B82F6", _, _) => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"5\" y=\"1\" width=\"1\" height=\"1\" fill=\"#3B82F6\"/>",
            "<rect x=\"8\" y=\"1\" width=\"1\" height=\"1\" fill=\"#3B82F6\"/>",
            "<rect x=\"11\" y=\"1\" width=\"1\" height=\"1\" fill=\"#3B82F6\"/>",
            "<rect x=\"4\" y=\"3\" width=\"8\" height=\"10\" fill=\"#60A5FA\"/>",
            "<rect x=\"5\" y=\"6\" width=\"2\" height=\"2\" fill=\"#1E3A8A\"/>",
            "<rect x=\"9\" y=\"6\" width=\"2\" height=\"2\" fill=\"#1E3A8A\"/>",
            "</svg>"
        ),
        ("#10B981", _, _) => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"3\" y=\"1\" width=\"1\" height=\"1\" fill=\"#F5B942\"/>",
            "<rect x=\"12\" y=\"1\" width=\"1\" height=\"1\" fill=\"#F5B942\"/>",
            "<rect x=\"4\" y=\"3\" width=\"8\" height=\"10\" fill=\"#34D399\"/>",
            "<rect x=\"5\" y=\"6\" width=\"2\" height=\"1\" fill=\"#2E2C29\"/>",
            "<rect x=\"9\" y=\"6\" width=\"2\" height=\"1\" fill=\"#2E2C29\"/>",
            "<rect x=\"6\" y=\"9\" width=\"4\" height=\"1\" fill=\"#2E2C29\"/>",
            "</svg>"
        ),
        ("#EF4444", _, _) => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"4\" y=\"3\" width=\"8\" height=\"10\" fill=\"#FCA5A5\"/>",
            "<rect x=\"5\" y=\"6\" width=\"1\" height=\"2\" fill=\"#991B1B\"/>",
            "<rect x=\"10\" y=\"6\" width=\"1\" height=\"2\" fill=\"#991B1B\"/>",
            "<rect x=\"6\" y=\"10\" width=\"4\" height=\"1\" fill=\"#991B1B\"/>",
            "</svg>"
        ),
        ("#94A3B8", _, _) => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"11\" y=\"1\" width=\"2\" height=\"1\" fill=\"#93C5FD\"/>",
            "<rect x=\"4\" y=\"4\" width=\"8\" height=\"9\" fill=\"#CBD5E1\"/>",
            "<rect x=\"5\" y=\"7\" width=\"2\" height=\"1\" fill=\"#334155\"/>",
            "<rect x=\"9\" y=\"7\" width=\"2\" height=\"1\" fill=\"#334155\"/>",
            "</svg>"
        ),
        _ => concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 16 16\" shape-rendering=\"crispEdges\">",
            "<rect x=\"4\" y=\"3\" width=\"8\" height=\"10\" fill=\"#818CF8\"/>",
            "<rect x=\"3\" y=\"5\" width=\"10\" height=\"6\" fill=\"#818CF8\"/>",
            "<rect x=\"5\" y=\"6\" width=\"1\" height=\"2\" fill=\"#2E2C29\"/>",
            "<rect x=\"10\" y=\"6\" width=\"1\" height=\"2\" fill=\"#2E2C29\"/>",
            "</svg>"
        ),
    }
}

fn invalid_pack(message: &str, detail: impl Into<String>) -> AppError {
    AppError::with_detail(ErrorCode::PetInvalidPack, message, detail)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::pets::{builtin_pets, DEFAULT_PET_FPS, PET_URL_PREFIX};

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(path, bytes).expect("write test file");
    }

    #[test]
    fn builtin_pets_match_contract_and_serialize_five_frame_arrays() {
        let pets = builtin_pets();
        let ids: Vec<&str> = pets.iter().map(|pet| pet.id.as_str()).collect();
        assert_eq!(ids, vec!["octo", "ghost", "mug", "tv", "cloud", "memo"]);
        assert_eq!(pets[0].name, "像素小章鱼");
        assert_eq!(pets[5].name, "像素小台灯");
        for pet in &pets {
            assert!(pet.builtin);
            assert_eq!(pet.fps, DEFAULT_PET_FPS);
            let value = serde_json::to_value(pet).expect("serialize pet summary");
            let frames = value["frames"].as_object().expect("frames is json object");
            assert_eq!(frames.len(), 5);
            for key in ["idle", "thinking", "happy", "error", "sleep"] {
                assert_eq!(frames.get(key), Some(&json!([])));
            }
        }
    }

    #[test]
    fn tc_014_imports_valid_five_state_pack_with_chinese_name_and_unique_id() {
        let root = TempDir::new().expect("create temp root");
        let src_dir = root.path().join("duck_pack");
        let pets_dir = root.path().join("pets");
        write_file(&src_dir.join("i0.png"), b"idle0");
        write_file(&src_dir.join("i1.png"), b"idle1");
        write_file(&src_dir.join("t0.svg"), b"<svg/>");
        write_file(&src_dir.join("h0.webp"), b"happy0");
        write_file(&src_dir.join("e0.png"), b"err0");
        write_file(&src_dir.join("s0.png"), b"sleep0");
        let manifest_path = src_dir.join("pet.json");
        write_file(
            &manifest_path,
            serde_json::to_vec(&json!({
                "name": "我的小鸭子",
                "fps": 6,
                "states": {
                    "idle": ["i0.png", "i1.png"],
                    "thinking": ["t0.svg"],
                    "happy": ["h0.webp"],
                    "error": ["e0.png"],
                    "sleep": ["s0.png"]
                }
            }))
            .expect("encode manifest")
            .as_slice(),
        );

        let first = import_pet_pack(&manifest_path, &pets_dir).expect("import from file");
        let second = import_pet_pack(&src_dir, &pets_dir).expect("import from directory");

        assert!(first.id.starts_with("custom_pet_"), "id={}", first.id);
        assert_eq!(first.id.len(), "custom_pet_".len() + 4);
        assert_ne!(first.id, second.id);
        assert_eq!(first.name, "我的小鸭子");
        assert!(!first.builtin);
        assert_eq!(first.fps, 6);

        let expected_prefix = format!("{PET_URL_PREFIX}/{}/", first.id);
        assert_eq!(first.frames.idle.len(), 2);
        assert_eq!(first.frames.thinking.len(), 1);
        assert_eq!(first.frames.happy.len(), 1);
        assert_eq!(first.frames.error.len(), 1);
        assert_eq!(first.frames.sleep.len(), 1);
        for url in first
            .frames
            .idle
            .iter()
            .chain(&first.frames.thinking)
            .chain(&first.frames.happy)
            .chain(&first.frames.error)
            .chain(&first.frames.sleep)
        {
            assert!(url.starts_with(&expected_prefix), "url={url}");
        }
        assert!(pets_dir.join(&first.id).join("pet.json").is_file());
    }

    #[test]
    fn tc_015_missing_or_empty_states_fallback_to_idle_and_default_fps() {
        let root = TempDir::new().expect("create temp root");
        let src_dir = root.path().join("minimal_pack");
        let pets_dir = root.path().join("pets");
        write_file(&src_dir.join("base.png"), b"idle-frame");
        write_file(
            &src_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "Pixel-Cat",
                "states": {
                    "idle": ["base.png"],
                    "thinking": [],
                    "happy": null
                }
            }))
            .expect("encode manifest")
            .as_slice(),
        );

        let pet = import_pet_pack(&src_dir, &pets_dir).expect("import minimal pack");
        assert!(pet.id.starts_with("custom_pixel_cat_"), "id={}", pet.id);
        assert_eq!(pet.fps, DEFAULT_PET_FPS);
        assert_eq!(pet.frames.idle.len(), 1);
        assert_eq!(pet.frames.thinking, pet.frames.idle);
        assert_eq!(pet.frames.happy, pet.frames.idle);
        assert_eq!(pet.frames.error, pet.frames.idle);
        assert_eq!(pet.frames.sleep, pet.frames.idle);
    }

    #[test]
    fn tc_016_flattens_duplicate_basenames_without_overwriting() {
        let root = TempDir::new().expect("create temp root");
        let src_dir = root.path().join("nested_pack");
        let pets_dir = root.path().join("pets");
        write_file(&src_dir.join("a/0.PNG"), b"idle-bytes");
        write_file(&src_dir.join("b/0.png"), b"happy-bytes");
        write_file(
            &src_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "Nested",
                "states": {
                    "idle": ["a/0.PNG"],
                    "happy": ["b/0.png"]
                }
            }))
            .expect("encode manifest")
            .as_slice(),
        );

        let pet = import_pet_pack(&src_dir, &pets_dir).expect("import nested pack");
        let pet_dir = pets_dir.join(&pet.id);
        assert_eq!(
            pet.frames.idle,
            vec![format!("{PET_URL_PREFIX}/{}/idle_0.png", pet.id)]
        );
        assert_eq!(
            pet.frames.happy,
            vec![format!("{PET_URL_PREFIX}/{}/happy_0.png", pet.id)]
        );
        assert_eq!(
            fs::read(pet_dir.join("idle_0.png")).expect("read idle_0"),
            b"idle-bytes"
        );
        assert_eq!(
            fs::read(pet_dir.join("happy_0.png")).expect("read happy_0"),
            b"happy-bytes"
        );
    }

    #[test]
    fn tc_017_rejects_traversal_and_absolute_paths_without_leftover_dir() {
        let root = TempDir::new().expect("create temp root");
        let secret_path = root.path().join("secret.png");
        let src_dir = root.path().join("evil_pack");
        let pets_dir = root.path().join("pets");
        fs::create_dir_all(&pets_dir).expect("create pets dir");
        write_file(&secret_path, b"secret");
        write_file(&src_dir.join("ok.png"), b"ok");
        write_file(
            &src_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "Evil",
                "states": {
                    "idle": ["ok.png"],
                    "happy": ["../secret.png"]
                }
            }))
            .expect("encode manifest")
            .as_slice(),
        );

        let err = import_pet_pack(&src_dir, &pets_dir).expect_err("must reject traversal");
        assert_eq!(err.code, ErrorCode::PetInvalidPack);
        assert_eq!(
            fs::read_dir(&pets_dir).expect("read pets dir").count(),
            0,
            "pets_dir must have no leftover partial directory"
        );

        let abs_src = root.path().join("abs_pack");
        write_file(&abs_src.join("ok.png"), b"ok");
        write_file(
            &abs_src.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "AbsEvil",
                "states": {
                    "idle": [secret_path.to_string_lossy().to_string()]
                }
            }))
            .expect("encode manifest")
            .as_slice(),
        );
        let err = import_pet_pack(&abs_src, &pets_dir).expect_err("must reject absolute path");
        assert_eq!(err.code, ErrorCode::PetInvalidPack);
        assert_eq!(fs::read_dir(&pets_dir).expect("read pets dir").count(), 0);
    }

    #[test]
    fn tc_018_rejects_invalid_manifest_fields_extensions_and_oversized_files() {
        let root = TempDir::new().expect("create temp root");
        let pets_dir = root.path().join("pets");
        type InvalidPackCase<'a> = (&'a str, serde_json::Value, Option<(&'a str, Vec<u8>)>);
        let cases: Vec<InvalidPackCase<'_>> = vec![
            (
                "missing_idle",
                json!({ "name": "Bad", "states": { "happy": ["a.png"] } }),
                Some(("a.png", b"x".to_vec())),
            ),
            (
                "empty_idle",
                json!({ "name": "Bad", "states": { "idle": [] } }),
                None,
            ),
            (
                "fps_zero",
                json!({ "name": "Bad", "fps": 0, "states": { "idle": ["a.png"] } }),
                Some(("a.png", b"x".to_vec())),
            ),
            (
                "fps_31",
                json!({ "name": "Bad", "fps": 31, "states": { "idle": ["a.png"] } }),
                Some(("a.png", b"x".to_vec())),
            ),
            (
                "bad_ext",
                json!({ "name": "Bad", "states": { "idle": ["payload.exe"] } }),
                Some(("payload.exe", b"mz".to_vec())),
            ),
            (
                "oversized_513kb",
                json!({ "name": "Bad", "states": { "idle": ["big.png"] } }),
                Some(("big.png", vec![0u8; 513 * 1024])),
            ),
            (
                "blank_name",
                json!({ "name": "   ", "states": { "idle": ["a.png"] } }),
                Some(("a.png", b"x".to_vec())),
            ),
            (
                "too_long_name",
                json!({ "name": "鸭".repeat(41), "states": { "idle": ["a.png"] } }),
                Some(("a.png", b"x".to_vec())),
            ),
        ];

        for (case_name, manifest, asset) in cases {
            let src_dir = root.path().join(case_name);
            if let Some((file_name, bytes)) = asset {
                write_file(&src_dir.join(file_name), &bytes);
            }
            write_file(
                &src_dir.join("pet.json"),
                serde_json::to_vec(&manifest).expect("encode").as_slice(),
            );
            let err = import_pet_pack(&src_dir, &pets_dir)
                .expect_err(&format!("case {case_name} must fail"));
            assert_eq!(err.code, ErrorCode::PetInvalidPack, "case={case_name}");
        }

        let boundary_dir = root.path().join("boundary_ok");
        write_file(&boundary_dir.join("exact.png"), &vec![1u8; 512 * 1024]);
        write_file(
            &boundary_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "鸭".repeat(40),
                "fps": 30,
                "states": { "idle": ["exact.png"] }
            }))
            .expect("encode")
            .as_slice(),
        );
        let ok_pet = import_pet_pack(&boundary_dir, &pets_dir).expect("512KB/40char/fps30 ok");
        assert_eq!(ok_pet.fps, 30);
    }

    #[test]
    fn lists_builtins_plus_valid_custom_pets_and_skips_corrupt_entries() {
        let root = TempDir::new().expect("create temp root");
        let missing_dir = root.path().join("does_not_exist");
        assert_eq!(list_all_pets(&missing_dir).len(), 6);

        let src_dir = root.path().join("duck");
        let pets_dir = root.path().join("pets");
        write_file(&src_dir.join("a.png"), b"img");
        write_file(
            &src_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "Duck",
                "fps": 8,
                "states": { "idle": ["a.png"] }
            }))
            .expect("encode")
            .as_slice(),
        );
        let imported = import_pet_pack(&src_dir, &pets_dir).expect("import duck");

        write_file(&pets_dir.join("custom_broken_0001/pet.json"), b"{bad json");
        write_file(
            &pets_dir.join("custom_empty_0002/pet.json"),
            serde_json::to_vec(&json!({
                "name": "Empty",
                "fps": 5,
                "states": { "idle": [], "thinking": [], "happy": [], "error": [], "sleep": [] }
            }))
            .expect("encode")
            .as_slice(),
        );
        write_file(
            &pets_dir.join("custom_evil_0003/pet.json"),
            serde_json::to_vec(&json!({
                "name": "Evil",
                "fps": 5,
                "states": { "idle": ["../x.png"], "thinking": [], "happy": [], "error": [], "sleep": [] }
            }))
            .expect("encode")
            .as_slice(),
        );
        write_file(
            &pets_dir.join("other_dir/pet.json"),
            serde_json::to_vec(&json!({
                "name": "Ignored",
                "fps": 5,
                "states": { "idle": ["a.png"], "thinking": [], "happy": [], "error": [], "sleep": [] }
            }))
            .expect("encode")
            .as_slice(),
        );

        let all = list_all_pets(&pets_dir);
        assert_eq!(all.len(), 7);
        assert_eq!(all[0].id, "octo");
        assert_eq!(all[6], imported);
    }

    #[test]
    fn deletes_custom_pet_and_rejects_builtin_traversal_and_missing_ids() {
        let root = TempDir::new().expect("create temp root");
        let pets_dir = root.path().join("pets");
        let outside = root.path().join("keep_me");
        write_file(&outside.join("file.txt"), b"safe");

        for builtin_id in ["octo", "ghost", "mug", "tv", "cloud", "memo"] {
            let err = delete_custom_pet(builtin_id, &pets_dir).expect_err("reject builtin");
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }
        for bad_id in ["", "..", "../keep_me", "custom_a/b", "custom_a\\b", "."] {
            let err = delete_custom_pet(bad_id, &pets_dir).expect_err("reject bad id");
            assert_eq!(err.code, ErrorCode::ConfigInvalid, "bad_id={bad_id}");
        }
        assert!(outside.join("file.txt").is_file());

        let err = delete_custom_pet("custom_missing_9999", &pets_dir).expect_err("missing");
        assert_eq!(err.code, ErrorCode::PetNotFound);

        let src_dir = root.path().join("duck");
        write_file(&src_dir.join("a.png"), b"img");
        write_file(
            &src_dir.join("pet.json"),
            serde_json::to_vec(&json!({
                "name": "Duck",
                "states": { "idle": ["a.png"] }
            }))
            .expect("encode")
            .as_slice(),
        );
        let imported = import_pet_pack(&src_dir, &pets_dir).expect("import duck");
        assert!(pets_dir.join(&imported.id).is_dir());

        delete_custom_pet(&imported.id, &pets_dir).expect("delete custom pet");
        assert!(!pets_dir.join(&imported.id).exists());
        assert_eq!(list_all_pets(&pets_dir).len(), 6);
    }

    #[test]
    fn exports_valid_pet_template_with_hover_and_reimports_cleanly() {
        let root = TempDir::new().expect("create temp root");
        let export_parent = root.path().join("export");
        fs::create_dir_all(&export_parent).expect("create export parent");

        let template_dir = export_pet_template(&export_parent).expect("export pet template");
        assert!(template_dir.join("pet.json").is_file());
        assert!(template_dir.join("hover_0.svg").is_file());
        assert!(template_dir.join("宠物包制作规范.md").is_file());

        let pets_dir = root.path().join("pets");
        let imported = import_pet_pack(&template_dir.join("pet.json"), &pets_dir)
            .expect("re-import exported template");
        assert_eq!(imported.frames.hover.len(), 1);
        assert!(imported.frames.hover[0].starts_with(PET_URL_PREFIX));
    }
}
