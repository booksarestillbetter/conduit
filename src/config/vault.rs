// src/config/vault.rs
//! Passphrase encryption for backups.
//!
//! Version 2 envelopes record the Argon2id settings they were made with (so a future change of
//! defaults can still open old backups), bind the ciphertext to the format with AES-GCM
//! associated data, and wipe derived keys from memory after use. Version 1 envelopes (Argon2
//! defaults, no associated data) can still be opened.
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("Encryption failed: {0}")]
    EncryptionFailed(String),
    #[error("Decryption failed: {0}")]
    DecryptionFailed(String),
    #[error("Key derivation failed: {0}")]
    KeyDerivationFailed(String),
    #[error("Invalid vault envelope")]
    InvalidEnvelope,
}

/// Argon2id settings stored with a v2 envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct KdfParams {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        // 64 MiB, 3 passes: comfortably stronger than Argon2's library default.
        Self { m_cost_kib: 64 * 1024, t_cost: 3, p_cost: 1 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VaultEnvelope {
    pub version: u32,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf: Option<KdfParams>,
}

const CURRENT_VERSION: u32 = 2;
const AAD_V2: &[u8] = b"conduit-vault-v2";

fn b64(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
}

fn unb64(s: &str) -> Result<Vec<u8>, VaultError> {
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, s).map_err(|_| VaultError::InvalidEnvelope)
}

/// Derive a 256-bit key from a passphrase and salt using Argon2 defaults (v1 envelopes).
pub fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; 32], VaultError> {
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| VaultError::KeyDerivationFailed(e.to_string()))?;
    Ok(key)
}

fn derive_key_with(passphrase: &str, salt: &[u8], kdf: KdfParams) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    // Refuse absurd settings from a tampered file instead of trying to allocate them.
    if kdf.m_cost_kib > 1024 * 1024 || kdf.t_cost > 20 || kdf.p_cost == 0 || kdf.p_cost > 16 {
        return Err(VaultError::InvalidEnvelope);
    }
    let params = Params::new(kdf.m_cost_kib, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|e| VaultError::KeyDerivationFailed(e.to_string()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| VaultError::KeyDerivationFailed(e.to_string()))?;
    Ok(key)
}

/// Encrypts `plaintext` into a v2 envelope (AES-256-GCM, Argon2id key from the passphrase).
pub fn encrypt_with_passphrase(plaintext: &[u8], passphrase: &str) -> Result<VaultEnvelope, VaultError> {
    let mut salt = [0u8; 16];
    rand::rng().fill_bytes(&mut salt);
    let kdf = KdfParams::default();
    let key = derive_key_with(passphrase, &salt, kdf)?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| VaultError::EncryptionFailed(e.to_string()))?;

    let mut nonce_bytes = [0u8; 12];
    rand::rng().fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), Payload { msg: plaintext, aad: AAD_V2 })
        .map_err(|e| VaultError::EncryptionFailed(e.to_string()))?;

    Ok(VaultEnvelope {
        version: CURRENT_VERSION,
        salt_b64: b64(&salt),
        nonce_b64: b64(&nonce_bytes),
        ciphertext_b64: b64(&ciphertext),
        kdf: Some(kdf),
    })
}

/// Decrypts a v1 or v2 envelope. The result is wiped from memory when dropped.
pub fn decrypt_with_passphrase(envelope: &VaultEnvelope, passphrase: &str) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let salt = unb64(&envelope.salt_b64)?;
    let nonce_bytes = unb64(&envelope.nonce_b64)?;
    let ciphertext = unb64(&envelope.ciphertext_b64)?;
    if nonce_bytes.len() != 12 || salt.len() < 8 {
        return Err(VaultError::InvalidEnvelope);
    }
    let nonce = Nonce::from_slice(&nonce_bytes);
    let wrong = || VaultError::DecryptionFailed("wrong passphrase or damaged backup".to_string());

    let plaintext = match envelope.version {
        1 => {
            let key = Zeroizing::new(derive_key(passphrase, &salt)?);
            let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| VaultError::DecryptionFailed(e.to_string()))?;
            cipher.decrypt(nonce, ciphertext.as_slice()).map_err(|_| wrong())?
        }
        2 => {
            let kdf = envelope.kdf.ok_or(VaultError::InvalidEnvelope)?;
            let key = derive_key_with(passphrase, &salt, kdf)?;
            let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| VaultError::DecryptionFailed(e.to_string()))?;
            cipher
                .decrypt(nonce, Payload { msg: ciphertext.as_slice(), aad: AAD_V2 })
                .map_err(|_| wrong())?
        }
        other => return Err(VaultError::DecryptionFailed(format!("backup format version {other} is newer than this Conduit"))),
    };
    Ok(Zeroizing::new(plaintext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_round_trip_and_wrong_passphrase() {
        let env = encrypt_with_passphrase(b"hello", "correct horse battery").unwrap();
        assert_eq!(env.version, 2);
        assert_eq!(decrypt_with_passphrase(&env, "correct horse battery").unwrap().as_slice(), b"hello");
        assert!(decrypt_with_passphrase(&env, "wrong").is_err());
    }

    #[test]
    fn v1_envelopes_still_open() {
        let salt = [7u8; 16];
        let key = derive_key("old pass", &salt).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [1u8; 12];
        let ct = cipher.encrypt(Nonce::from_slice(&nonce), b"legacy".as_ref()).unwrap();
        let env = VaultEnvelope { version: 1, salt_b64: b64(&salt), nonce_b64: b64(&nonce), ciphertext_b64: b64(&ct), kdf: None };
        assert_eq!(decrypt_with_passphrase(&env, "old pass").unwrap().as_slice(), b"legacy");
    }

    #[test]
    fn tampered_version_or_params_are_refused() {
        let mut env = encrypt_with_passphrase(b"x", "pass phrase here").unwrap();
        env.version = 1;
        assert!(decrypt_with_passphrase(&env, "pass phrase here").is_err());
        env.version = 2;
        env.kdf = Some(KdfParams { m_cost_kib: u32::MAX, t_cost: 1, p_cost: 1 });
        assert!(decrypt_with_passphrase(&env, "pass phrase here").is_err());
    }
}
