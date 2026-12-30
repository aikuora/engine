//! What `egress` asks to open.

use protocol::ProviderKind;

use super::entry::Entry;
use super::sealed_credential::SealedCredential;

/// An entry `egress` asks to open, and for a model key the kind of the provider it must have
/// been sealed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedCredential {
    entry: Entry,
    kind: Option<ProviderKind>,
}

impl WantedCredential {
    /// `None` when a model key's kind is missing, or another purpose names one.
    pub fn new(entry: Entry, kind: Option<ProviderKind>) -> Option<Self> {
        entry.takes(kind).then_some(Self { entry, kind })
    }

    pub fn entry(&self) -> &Entry {
        &self.entry
    }

    /// Whether `sealed` was stored for the kind asked: a model key kept for another kind under
    /// the same name is not this one.
    pub fn fits(&self, sealed: &SealedCredential) -> bool {
        sealed.kind == self.kind
    }
}

#[cfg(test)]
mod tests {
    use protocol::Purpose;
    use serde_json::json;

    use super::super::sealed_credential::read;
    use super::super::sealed_credential::tests::{sealed, with};
    use super::*;

    #[test]
    fn a_wanted_model_key_names_its_kind_and_fits_only_a_key_of_that_kind() {
        let model = || Entry::new(Purpose::Model, "main").unwrap();
        let connector = || Entry::new(Purpose::Connector, "main").unwrap();
        assert!(WantedCredential::new(model(), None).is_none());
        assert!(WantedCredential::new(connector(), Some(ProviderKind::Anthropic)).is_none());
        let anthropic = WantedCredential::new(model(), Some(ProviderKind::Anthropic)).unwrap();
        let kinded = |kind: &str| read(&with("kind", json!(kind))).unwrap();
        assert!(anthropic.fits(&kinded("anthropic")));
        assert!(!anthropic.fits(&kinded("openai")));
        assert!(!anthropic.fits(&read(sealed().to_string().as_bytes()).unwrap()));
        let wanted_connector = WantedCredential::new(connector(), None).unwrap();
        assert!(wanted_connector.fits(&read(sealed().to_string().as_bytes()).unwrap()));
        assert!(!wanted_connector.fits(&kinded("anthropic")));
    }
}
