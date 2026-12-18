//! @brief Read-only `selask-pet` custom URI protocol resolution and path confinement.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use percent_encoding::percent_decode_str;

/// @brief Registered Tauri custom URI scheme name for pet assets.
pub const PET_PROTOCOL_SCHEME: &str = "selask-pet";
/// @brief Base HTTP origin mapped by WebView2 for the `selask-pet` scheme on Windows.
pub const PET_URL_PREFIX: &str = "http://selask-pet.localhost";
/// @brief HTTP status code returned for path traversal, malformed paths, or disallowed files.
pub const HTTP_FORBIDDEN: u16 = 403;
/// @brief HTTP status code returned when a valid asset request targets a missing file.
pub const HTTP_NOT_FOUND: u16 = 404;

const EXPECTED_URI_SEGMENTS: usize = 2;

/// @brief Resolved asset byte payload paired with its static MIME content type.
pub type ResolvedAsset = (Vec<u8>, &'static str);

/// @brief Map a lowercased or mixed-case image extension to its allowed MIME type.
pub fn mime_type_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// @brief Build the frontend-accessible `selask-pet` URL for a custom pet frame file.
pub fn build_pet_asset_url(pet_id: &str, file_name: &str) -> String {
    format!("{PET_URL_PREFIX}/{pet_id}/{file_name}")
}

/// @brief Resolve a read-only pet asset under `pets_dir`, returning `(bytes, mime)` or `403`/`404`.
pub fn resolve_pet_asset(pets_dir: &Path, uri_path: &str) -> Result<ResolvedAsset, u16> {
    let (pet_id, file_name) = parse_asset_segments(uri_path)?;
    let canon_pets_dir = canonicalize_or_status(pets_dir)?;
    let candidate = canon_pets_dir.join(&pet_id).join(&file_name);
    let canon_target = canonicalize_or_status(&candidate)?;

    if !canon_target.starts_with(&canon_pets_dir) {
        return Err(HTTP_FORBIDDEN);
    }
    if !canon_target.is_file() {
        return Err(HTTP_NOT_FOUND);
    }

    let mime = canon_target
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(mime_type_for_extension)
        .ok_or(HTTP_FORBIDDEN)?;

    let bytes = fs::read(&canon_target).map_err(|err| map_io_status(err.kind()))?;
    Ok((bytes, mime))
}

/// @brief Check whether a path segment is a single non-empty name without traversal or separators.
pub(crate) fn is_safe_single_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && !value.contains("..")
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains(':')
        && !value.contains('\0')
}

fn parse_asset_segments(uri_path: &str) -> Result<(String, String), u16> {
    let without_query = uri_path.split(['?', '#']).next().unwrap_or("");
    let trimmed = without_query.trim_start_matches('/');
    let decoded = percent_decode_str(trimmed)
        .decode_utf8()
        .map_err(|_| HTTP_FORBIDDEN)?;

    if decoded.contains("..") || decoded.contains('\\') {
        return Err(HTTP_FORBIDDEN);
    }

    let segments: Vec<&str> = decoded.split('/').collect();
    if segments.len() != EXPECTED_URI_SEGMENTS
        || segments.iter().any(|seg| !is_safe_single_segment(seg))
    {
        return Err(HTTP_FORBIDDEN);
    }

    Ok((segments[0].to_string(), segments[1].to_string()))
}

fn canonicalize_or_status(path: &Path) -> Result<std::path::PathBuf, u16> {
    fs::canonicalize(path).map_err(|err| map_io_status(err.kind()))
}

fn map_io_status(kind: ErrorKind) -> u16 {
    if kind == ErrorKind::NotFound {
        HTTP_NOT_FOUND
    } else {
        HTTP_FORBIDDEN
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn tc_019_resolves_valid_missing_and_traversal_paths() {
        let root = TempDir::new().expect("create temp root");
        let pets_dir = root.path().join("pets");
        let pet_dir = pets_dir.join("custom_pet_ab12");
        fs::create_dir_all(&pet_dir).expect("create pet dir");
        fs::write(root.path().join("config.json"), b"{\"secret\":true}").expect("write config");
        fs::write(pet_dir.join("idle_0.png"), b"png-bytes").expect("write png");
        fs::write(pet_dir.join("idle_1.svg"), b"<svg/>").expect("write svg");
        fs::write(pet_dir.join("idle_2.WEBP"), b"webp-bytes").expect("write webp");
        fs::write(pet_dir.join("pet.json"), b"{}").expect("write manifest");

        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/idle_0.png?v=1"),
            Ok((b"png-bytes".to_vec(), "image/png"))
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/idle_1.svg"),
            Ok((b"<svg/>".to_vec(), "image/svg+xml"))
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/idle_2.WEBP"),
            Ok((b"webp-bytes".to_vec(), "image/webp"))
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/missing.png"),
            Err(HTTP_NOT_FOUND)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/../../config.json"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/%2e%2e/%2e%2e/config.json"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12\\idle_0.png"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/only_one_segment"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/nested/idle_0.png"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            resolve_pet_asset(&pets_dir, "/custom_pet_ab12/pet.json"),
            Err(HTTP_FORBIDDEN)
        );
        assert_eq!(
            build_pet_asset_url("custom_pet_ab12", "idle_0.png"),
            "http://selask-pet.localhost/custom_pet_ab12/idle_0.png"
        );
    }
}
