//! Keys: each project's key pair for sealing, its private key kept only wrapped by the master key,
//! which a key service holds. The HPKE library, the key service and the store stay behind this
//! interface. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
mod service;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use adapters::seal;
pub use adapters::{OpenBaoMasterKey, PostgresKeyStore, router};
pub use application::OpenSealedError;
pub use domain::Sealing;
pub use service::Keys;
