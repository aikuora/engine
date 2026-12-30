//! A sealed credential, and the checks it passes before vault tries to open it.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{ProviderKind, SEALED_FORMAT, SEALED_MAX_BYTES, Sealed, sealed_info};

use crate::ids::{ProjectId, lowercase_uuid};

use super::entry::Entry;

/// HPKE's encapsulated key with X25519, in bytes.
const ENC_BYTES: usize = 32;
/// The shortest ciphertext: AES-128-GCM's 16-byte tag and one byte.
const CIPHERTEXT_MIN_BYTES: usize = 17;

/// Why a body is not a sealed credential vault may try to open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotSealed {
    #[error("the sealed credential is over {SEALED_MAX_BYTES} bytes")]
    TooLarge,
    #[error("the body is not one sealed credential of the format")]
    NotTheFormat,
    #[error("the sealed credential's {0} is not valid")]
    Invalid(&'static str),
}

/// A sealed credential of the format, its bytes decoded, not opened yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedCredential {
    /// The id of the key it is sealed for, in lowercase.
    pub key: String,
    /// Its one-use ticket, in lowercase.
    pub ticket: String,
    /// The model provider's kind a model key is sealed for; `None` for any other credential.
    pub kind: Option<ProviderKind>,
    pub enc: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

/// Reads `body` as one sealed credential of the format, refusing anything else: a larger body, a
/// credential in clear, several at once, or parts that are not what the format says.
pub fn read(body: &[u8]) -> Result<SealedCredential, NotSealed> {
    if body.len() > SEALED_MAX_BYTES {
        return Err(NotSealed::TooLarge);
    }
    let sealed: Sealed = serde_json::from_slice(body).map_err(|_| NotSealed::NotTheFormat)?;
    SealedCredential::check(&sealed)
}

impl SealedCredential {
    pub fn check(sealed: &Sealed) -> Result<Self, NotSealed> {
        if sealed.format != SEALED_FORMAT {
            return Err(NotSealed::Invalid("format"));
        }
        let uuid = |text: &str, part| lowercase_uuid(text).ok_or(NotSealed::Invalid(part));
        let bytes = |text: &str, part, shortest: usize, longest: usize| {
            URL_SAFE_NO_PAD
                .decode(text)
                .ok()
                .filter(|bytes| (shortest..=longest).contains(&bytes.len()))
                .ok_or(NotSealed::Invalid(part))
        };
        Ok(Self {
            key: uuid(&sealed.key, "key")?,
            ticket: uuid(&sealed.ticket, "ticket")?,
            kind: sealed.kind,
            enc: bytes(&sealed.enc, "enc", ENC_BYTES, ENC_BYTES)?,
            ciphertext: bytes(
                &sealed.ciphertext,
                "ciphertext",
                CIPHERTEXT_MIN_BYTES,
                SEALED_MAX_BYTES,
            )?,
        })
    }

    /// Refuses a model key that names no kind, and any other credential that names one.
    pub fn bound_to(&self, entry: &Entry) -> Result<(), NotSealed> {
        if entry.takes(self.kind) {
            Ok(())
        } else {
            Err(NotSealed::Invalid("kind"))
        }
    }

    /// The `info` these bytes open with only if they were sealed as `entry` of `project`, for the
    /// kind they name.
    pub fn info(&self, project: &ProjectId, entry: &Entry) -> Vec<u8> {
        sealed_info(
            project.as_str(),
            entry.purpose(),
            entry.name(),
            self.kind,
            &self.ticket,
        )
    }
}

#[cfg(test)]
pub mod tests;
