use aes_gcm::{
  Aes256Gcm, Nonce,
  aead::{Aead, KeyInit, OsRng, rand_core::RngCore},
};
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::errors::AppError;

const NONCE_SIZE: usize = 12;
const KEY_SIZE: usize = 32;

/// Encrypts a private key using AES-256-GCM.
///
/// Returns a Base64-encoded string containing:
/// nonce (12 bytes) + ciphertext + authentication tag.
pub fn encrypt_private_key(
  private_key: &str,
  encryption_key: &[u8; KEY_SIZE],
) -> Result<String, AppError> {
  let cipher = Aes256Gcm::new_from_slice(encryption_key).map_err(|_| AppError::InvalidKey)?;

  let mut nonce_bytes = [0u8; NONCE_SIZE];
  OsRng.fill_bytes(&mut nonce_bytes);

  let nonce = Nonce::from_slice(&nonce_bytes);

  let ciphertext = cipher
    .encrypt(nonce, private_key.as_bytes())
    .map_err(|_| AppError::EncryptionFailed)?;

  let mut encrypted_data = Vec::with_capacity(NONCE_SIZE + ciphertext.len());

  encrypted_data.extend_from_slice(&nonce_bytes);
  encrypted_data.extend_from_slice(&ciphertext);

  Ok(STANDARD.encode(encrypted_data))
}

/// Decrypts a Base64-encoded encrypted private key.
pub fn decrypt_private_key(
  encrypted_private_key: &str,
  encryption_key: &[u8; KEY_SIZE],
) -> Result<String, AppError> {
  let encrypted_data = STANDARD
    .decode(encrypted_private_key)
    .map_err(|_| AppError::InvalidBase64)?;

  if encrypted_data.len() <= NONCE_SIZE {
    return Err(AppError::InvalidFormat);
  }

  let cipher = Aes256Gcm::new_from_slice(encryption_key).map_err(|_| AppError::InvalidKey)?;

  let (nonce_bytes, ciphertext) = encrypted_data.split_at(NONCE_SIZE);
  let nonce = Nonce::from_slice(nonce_bytes);

  let decrypted = cipher
    .decrypt(nonce, ciphertext)
    .map_err(|_| AppError::DecryptionFailed)?;

  String::from_utf8(decrypted).map_err(|_| AppError::DecryptionFailed)
}

pub fn load_encryption_key(encoded_key: &str) -> Result<[u8; 32], AppError> {
  let decoded = STANDARD
    .decode(encoded_key)
    .map_err(|_| AppError::InvalidBase64)?;

  let key: [u8; 32] = decoded.try_into().map_err(|_| AppError::InvalidKey)?;

  Ok(key)
}
