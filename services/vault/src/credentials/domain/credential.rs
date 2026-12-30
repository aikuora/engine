//! A credential, which never shows itself where it could be logged or printed.

use std::fmt;

/// A secret that opens a connector's external system, an OIDC client's secret, or a model
/// provider's key.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    /// A credential is never empty.
    pub fn new(secret: String) -> Option<Self> {
        (!secret.is_empty()).then_some(Self(secret))
    }

    /// The credential sealed bytes held, when it is text.
    pub fn opened(bytes: Vec<u8>) -> Option<Self> {
        String::from_utf8(bytes).ok().and_then(Self::new)
    }

    /// The secret itself, for the one answer that hands it to `egress`.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credential(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credential_never_shows_itself() {
        let credential = Credential::new("a-key".to_owned()).unwrap();
        assert_eq!(format!("{credential:?}"), "Credential(hidden)");
        assert_eq!(credential.reveal(), "a-key");
        assert!(Credential::new(String::new()).is_none());
    }

    #[test]
    fn opened_bytes_are_a_credential_only_when_they_are_text() {
        assert_eq!(
            Credential::opened(b"a-key".to_vec()).map(|found| found.reveal().to_owned()),
            Some("a-key".to_owned())
        );
        assert!(Credential::opened(Vec::new()).is_none());
        assert!(Credential::opened(vec![0xff, 0xfe]).is_none());
    }
}
