//! What a build needs: where builds come from, the compiler, the reader of a component's manifest,
//! and the keeper of what that reader compiled.

mod component_keeper;

use std::future::Future;

use super::domain::{Build, Outcome};

pub use component_keeper::ComponentKeeper;

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// `conductor`'s builds, for this sandbox's one project.
pub trait BuildSource: Send + Sync {
    /// The next version to build; `None` when none waits.
    fn next(&self) -> impl Future<Output = Result<Option<Build>, PortError>> + Send;

    fn report(
        &self,
        version_id: &str,
        outcome: Outcome,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// Compiles a bundle into a component, with no network, within the build's limits; fails with a
/// reason the builder can read.
pub trait Compiler: Send + Sync {
    fn compile(&self, build: &Build) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

/// A component's manifest read twice.
#[derive(Debug)]
pub struct Read<C> {
    /// What the component was compiled into to be read.
    pub compiled: C,
    /// Each read's manifest, or why the component stopped.
    pub answers: [Result<String, String>; 2],
}

/// Reads a component's manifest with nothing granted, within the build's limits.
pub trait ManifestReader: Send + Sync {
    /// A component compiled.
    type Compiled: Send;

    /// Calls the component's `manifest` export twice, each time in a fresh store and instance;
    /// loading fails with a reason.
    fn read_twice(
        &self,
        component: Vec<u8>,
    ) -> impl Future<Output = Result<Read<Self::Compiled>, String>> + Send;
}
