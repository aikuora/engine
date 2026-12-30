//! The entry a credential fills in its project.

use protocol::{ISSUER_MAX_CHARS, ProviderKind, Purpose};

/// What a credential is for, and its name within its project: a connector's name, an OIDC
/// provider's issuer, or a declared model provider's name. An entry holds one credential, so a
/// model key replaces the one stored under its name whatever kind that one was sealed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    purpose: Purpose,
    name: String,
}

impl Entry {
    /// `None` when `name` is empty, longer than an issuer may be, or holds whitespace or a control
    /// character.
    pub fn new(purpose: Purpose, name: &str) -> Option<Self> {
        let fits = !name.is_empty() && name.chars().count() <= ISSUER_MAX_CHARS;
        let plain = !name
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());
        (fits && plain).then(|| Self {
            purpose,
            name: name.to_owned(),
        })
    }

    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether a credential sealed for `kind` may fill this entry: a model key names its provider's
    /// kind, and nothing else names one.
    pub fn takes(&self, kind: Option<ProviderKind>) -> bool {
        kind.is_some() == (self.purpose == Purpose::Model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_named_plainly_and_within_an_issuers_length() {
        assert!(Entry::new(Purpose::OidcClient, "https://accounts.acme.example").is_some());
        // A local platform's provider, which only conductor decides whether to trust.
        assert!(Entry::new(Purpose::OidcClient, "http://localhost:5556/dex").is_some());
        let longest = "a".repeat(ISSUER_MAX_CHARS);
        assert!(Entry::new(Purpose::Connector, &longest).is_some());
        for name in [
            String::new(),
            "a".repeat(ISSUER_MAX_CHARS + 1),
            "two words".to_owned(),
            "notes\n".to_owned(),
            "notes\u{0}".to_owned(),
        ] {
            assert!(Entry::new(Purpose::Connector, &name).is_none(), "{name:?}");
        }
    }
}
