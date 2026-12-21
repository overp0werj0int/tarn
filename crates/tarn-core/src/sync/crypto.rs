//! Encryption before upload: AES-256-GCM, with keys from the passphrase by PBKDF2-HMAC-SHA256.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

use super::sign::{hex, hmac};

pub const ITERATIONS: u32 = 600_000;
const MAGIC: &[u8] = b"QUIRE1";

#[derive(Clone)]
pub struct Keys {
    enc: [u8; 32],
    names: [u8; 32],
}

/// 64 bytes from the passphrase: the first 32 encrypt, the last 32 name the objects.
pub fn derive(pass: &str, salt: &[u8], iterations: u32) -> Keys {
    let mut out = [0u8; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pass.as_bytes(), salt, iterations, &mut out);
    let mut enc = [0u8; 32];
    let mut names = [0u8; 32];
    enc.copy_from_slice(&out[..32]);
    names.copy_from_slice(&out[32..]);
    Keys { enc, names }
}

pub fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).expect("the system has a random source");
    b
}

/// `QUIRE1`, a 12-byte nonce, then the ciphertext with its tag.
pub fn seal(k: &Keys, plain: &[u8]) -> Vec<u8> {
    let cipher = Aes256Gcm::new_from_slice(&k.enc).expect("32-byte key");
    let nonce = random(12);
    let ct = cipher.encrypt(Nonce::from_slice(&nonce), plain).expect("AES-GCM encrypts any length");
    let mut out = Vec::with_capacity(MAGIC.len() + 12 + ct.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

pub fn open(k: &Keys, data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < MAGIC.len() + 12 + 16 || &data[..MAGIC.len()] != MAGIC {
        return Err("A remote file is not in Tarn's encrypted format.".into());
    }
    let cipher = Aes256Gcm::new_from_slice(&k.enc).expect("32-byte key");
    let (nonce, ct) = data[MAGIC.len()..].split_at(12);
    cipher.decrypt(Nonce::from_slice(nonce), ct).map_err(|_| "The passphrase does not open the remote notes.".to_string())
}

/// The object name of a note, so the store never sees the note's path.
pub fn object_name(k: &Keys, path: &str) -> String {
    format!("objects/{}.bin", &hex(&hmac(&k.names, path.as_bytes()))[..40])
}
