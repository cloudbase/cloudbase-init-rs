//! Mirrors `cloudbaseinit.utils.crypt`.

use base64::Engine;
use rsa::pkcs1v15::Pkcs1v15Encrypt;
use rsa::{BigUint, RsaPublicKey};

use crate::exception::{CloudbaseError, Result};

pub type CryptException = CloudbaseError;

/// Mirrors `CryptManager`: encrypts passwords with an OpenSSH RSA public key
/// using PKCS#1 v1.5 padding and returns the base64-encoded ciphertext.
#[derive(Debug, Default, Clone, Copy)]
pub struct CryptManager;

impl CryptManager {
    pub fn new() -> Self {
        Self
    }

    pub fn public_encrypt(&self, ssh_pub_key: &str, password: &str) -> Result<Vec<u8>> {
        const SSH_RSA_PREFIX: &str = "ssh-rsa ";
        if !ssh_pub_key.starts_with(SSH_RSA_PREFIX) {
            return Err(CloudbaseError::Crypt("Invalid SSH key".to_string()));
        }

        let mut parts = ssh_pub_key.split_whitespace();
        let _key_type = parts.next();
        let blob_b64 = parts
            .next()
            .ok_or_else(|| CloudbaseError::Crypt("Invalid SSH key".to_string()))?;
        let blob = base64::engine::general_purpose::STANDARD
            .decode(blob_b64)
            .map_err(|_| CloudbaseError::Crypt("Invalid SSH key".to_string()))?;

        let (key_type, rest) = read_string(&blob)
            .ok_or_else(|| CloudbaseError::Crypt("Invalid SSH key".to_string()))?;
        if key_type != b"ssh-rsa" {
            return Err(CloudbaseError::Crypt("Invalid SSH key".to_string()));
        }
        let (e_bytes, rest) = read_string(rest)
            .ok_or_else(|| CloudbaseError::Crypt("Invalid SSH key".to_string()))?;
        let (n_bytes, _) = read_string(rest)
            .ok_or_else(|| CloudbaseError::Crypt("Invalid SSH key".to_string()))?;

        // SSH mpint values are signed big-endian two's complement integers;
        // strip a leading zero byte used to keep the value positive.
        let strip_sign = |bytes: &[u8]| -> Vec<u8> {
            let mut b = bytes;
            while b.len() > 1 && b[0] == 0 {
                b = &b[1..];
            }
            b.to_vec()
        };
        let e = BigUint::from_bytes_be(&strip_sign(e_bytes));
        let n = BigUint::from_bytes_be(&strip_sign(n_bytes));
        let public_key = RsaPublicKey::new(n, e)
            .map_err(|err| CloudbaseError::Crypt(format!("Invalid SSH key: {err}")))?;

        let mut rng = rand::rngs::OsRng;
        let encrypted = public_key
            .encrypt(&mut rng, Pkcs1v15Encrypt, password.as_bytes())
            .map_err(|err| CloudbaseError::Crypt(format!("Encryption failed: {err}")))?;
        Ok(base64::engine::general_purpose::STANDARD
            .encode(encrypted)
            .into_bytes())
    }
}

fn read_string(data: &[u8]) -> Option<(&[u8], &[u8])> {
    if data.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let rest = &data[4..];
    if rest.len() < len {
        return None;
    }
    Some((&rest[..len], &rest[len..]))
}
