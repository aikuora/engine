//! HPKE with the sealed format's suite.

use super::super::domain::{PrivateKey, PublicKey};

/// HPKE in base mode with DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM.
pub trait Cipher: Sync {
    /// A fresh key pair from the operating system's random source.
    fn generate(&self) -> (PrivateKey, PublicKey);

    /// The plaintext `ciphertext` holds, when it was sealed for `private`'s public key with
    /// `info` and this `enc`; `None` otherwise.
    fn open(
        &self,
        private: &PrivateKey,
        enc: &[u8],
        ciphertext: &[u8],
        info: &[u8],
    ) -> Option<Vec<u8>>;
}
