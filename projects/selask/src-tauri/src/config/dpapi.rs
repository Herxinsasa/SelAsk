//! @brief Secret encryption abstraction and Windows DPAPI implementation.

use crate::error::AppError;

/// @brief Trait abstracting symmetric or OS-backed encryption of API keys.
pub trait SecretCipher: Send + Sync {
    /// @brief Encrypt a plaintext secret into a Base64-encoded ciphertext string.
    fn encrypt(&self, plain: &str) -> Result<String, AppError>;
    /// @brief Decrypt a Base64-encoded ciphertext string back into plaintext.
    fn decrypt(&self, cipher_b64: &str) -> Result<String, AppError>;
}

/// @brief DPAPI secret cipher scoped to the current Windows user (`dwFlags = 0`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsDpapiCipher;

#[cfg(windows)]
mod platform {
    use std::slice;

    use base64::engine::general_purpose::STANDARD as BASE64;
    use base64::Engine;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    use crate::error::{AppError, ErrorCode};

    const DPAPI_CURRENT_USER_FLAGS: u32 = 0;

    struct OwnedCryptBlob(CRYPT_INTEGER_BLOB);

    impl OwnedCryptBlob {
        fn empty() -> Self {
            Self(CRYPT_INTEGER_BLOB::default())
        }

        fn as_bytes(&self) -> &[u8] {
            if self.0.cbData == 0 || self.0.pbData.is_null() {
                &[]
            } else {
                // SAFETY: Win32 DPAPI populated `pbData` with `cbData` readable bytes.
                unsafe { slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }
            }
        }
    }

    impl Drop for OwnedCryptBlob {
        fn drop(&mut self) {
            if !self.0.pbData.is_null() {
                // SAFETY: `pbData` was allocated by `CryptProtectData` or `CryptUnprotectData`.
                let _ = unsafe { LocalFree(Some(HLOCAL(self.0.pbData.cast()))) };
                self.0.pbData = std::ptr::null_mut();
                self.0.cbData = 0;
            }
        }
    }

    pub fn encrypt(plain: &str) -> Result<String, AppError> {
        let mut input = plain.as_bytes().to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(input.len())
                .map_err(|_| AppError::new(ErrorCode::SystemError, "密钥长度超出限制"))?,
            pbData: input.as_mut_ptr(),
        };
        let mut out_blob = OwnedCryptBlob::empty();

        // SAFETY: `in_blob` points to valid memory in `input`; `out_blob` is owned and freed on drop.
        unsafe {
            CryptProtectData(
                &in_blob,
                PCWSTR::null(),
                None,
                None,
                None,
                DPAPI_CURRENT_USER_FLAGS,
                &mut out_blob.0,
            )
        }
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "API 密钥加密失败",
                format!("dpapi protect failed: {}", err.code()),
            )
        })?;

        Ok(BASE64.encode(out_blob.as_bytes()))
    }

    pub fn decrypt(cipher_b64: &str) -> Result<String, AppError> {
        let mut encrypted = BASE64.decode(cipher_b64).map_err(|_| {
            AppError::with_detail(
                ErrorCode::KeyDecryptFailed,
                "API 密钥无法解密，请重新输入",
                "invalid base64 ciphertext",
            )
        })?;
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(encrypted.len())
                .map_err(|_| AppError::new(ErrorCode::KeyDecryptFailed, "API 密钥密文无效"))?,
            pbData: encrypted.as_mut_ptr(),
        };
        let mut out_blob = OwnedCryptBlob::empty();

        // SAFETY: `in_blob` points to `encrypted`; `out_blob` is owned and freed via `LocalFree`.
        unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                DPAPI_CURRENT_USER_FLAGS,
                &mut out_blob.0,
            )
        }
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::KeyDecryptFailed,
                "API 密钥无法在当前设备或账户下解密，请重新输入",
                format!("dpapi unprotect failed: {}", err.code()),
            )
        })?;

        String::from_utf8(out_blob.as_bytes().to_vec()).map_err(|_| {
            AppError::with_detail(
                ErrorCode::KeyDecryptFailed,
                "API 密钥无法解密，请重新输入",
                "decrypted payload is not valid utf-8",
            )
        })
    }
}

impl SecretCipher for WindowsDpapiCipher {
    fn encrypt(&self, plain: &str) -> Result<String, AppError> {
        #[cfg(windows)]
        {
            platform::encrypt(plain)
        }
        #[cfg(not(windows))]
        {
            let _ = plain;
            Err(AppError::new(
                crate::error::ErrorCode::SystemError,
                "当前平台不支持 DPAPI 加密",
            ))
        }
    }

    fn decrypt(&self, cipher_b64: &str) -> Result<String, AppError> {
        #[cfg(windows)]
        {
            platform::decrypt(cipher_b64)
        }
        #[cfg(not(windows))]
        {
            let _ = cipher_b64;
            Err(AppError::new(
                crate::error::ErrorCode::KeyDecryptFailed,
                "当前平台不支持 DPAPI 解密",
            ))
        }
    }
}
