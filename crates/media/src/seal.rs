//! Encryption for the add-on list, in transit and on disk.
//!
//! In transit: each request carries a fresh X25519 public key, and the website answers with bytes only that request can
//! open: its own public key (32), a nonce (12), and the AES-256-GCM ciphertext. The key is SHA-256 over a label, the
//! shared secret and both public keys. No long-term key is stored in the program.
//!
//! On disk: Windows data protection (DPAPI), tied to the person's Windows account.

use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

const LABEL: &[u8] = b"lara-list-1";

pub struct Request {
    secret: StaticSecret,
    public: PublicKey,
}

impl Request {
    pub fn new() -> Result<Self, String> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
        let secret = StaticSecret::from(seed);
        let public = PublicKey::from(&secret);
        Ok(Self { secret, public })
    }

    /// The public key as hex, for the request's header.
    pub fn public_key(&self) -> String {
        self.public.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Open the website's answer to this request.
    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let bad = || "The add-on list could not be read.".to_string();
        let (theirs, rest) = sealed.split_at_checked(32).ok_or_else(bad)?;
        let (nonce, text) = rest.split_at_checked(12).ok_or_else(bad)?;
        let theirs = PublicKey::from(<[u8; 32]>::try_from(theirs).map_err(|_| bad())?);
        let shared = self.secret.diffie_hellman(&theirs);
        if !shared.was_contributory() {
            return Err(bad());
        }
        let key = Sha256::new().chain_update(LABEL).chain_update(shared.as_bytes()).chain_update(self.public.as_bytes()).chain_update(theirs.as_bytes()).finalize();
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| bad())?;
        cipher.decrypt(Nonce::from_slice(nonce), text).map_err(|_| bad())
    }
}

/// Encrypt bytes for this Windows account. None where that is not available; the caller then keeps nothing.
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
}

#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    use std::ptr::{null, null_mut};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `input` points at `data` for the whole call and is only read. On success Windows allocates `output`,
    // which is copied and then released with LocalFree, as the API asks.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(bytes)
    }
}

#[cfg(not(windows))]
pub fn protect(_: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(not(windows))]
pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_request_that_asked_can_open_the_answer() {
        let me = Request::new().unwrap();
        let site = Request::new().unwrap();
        let shared = site.secret.diffie_hellman(&me.public);
        let key = Sha256::new().chain_update(LABEL).chain_update(shared.as_bytes()).chain_update(me.public.as_bytes()).chain_update(site.public.as_bytes()).finalize();
        let mut sealed = [site.public.as_bytes().as_slice(), &[5u8; 12]].concat();
        sealed.extend(Aes256Gcm::new_from_slice(&key).unwrap().encrypt(Nonce::from_slice(&[5u8; 12]), b"the list".as_slice()).unwrap());
        assert_eq!(me.open(&sealed).unwrap(), b"the list");
        assert!(Request::new().unwrap().open(&sealed).is_err());
        *sealed.last_mut().unwrap() ^= 1;
        assert!(me.open(&sealed).is_err());
        assert!(me.open(b"short").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_kept_copy_is_not_readable_as_text() {
        let kept = protect(b"the add-on list").unwrap();
        assert!(!kept.windows(6).any(|w| w == b"add-on"));
        assert_eq!(unprotect(&kept).unwrap(), b"the add-on list");
        assert!(unprotect(b"{\"payload\":1}").is_none());
    }
}
