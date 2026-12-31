//! The project's kept compiled components, where its runs look for theirs: a build leaves there what
//! it compiled, in an engine with a run's settings, tagged as a run's own.

use wasmtime::component::Component;

use super::super::ports::ComponentKeeper;
use crate::runs::Kept;

pub struct WasmtimeComponentKeeper {
    kept: Kept,
}

impl WasmtimeComponentKeeper {
    /// Keeps in `kept`, the same one the project's runs load from.
    pub fn new(kept: Kept) -> Self {
        Self { kept }
    }
}

impl ComponentKeeper<Component> for WasmtimeComponentKeeper {
    async fn keep(&self, component: &[u8], compiled: Component) {
        let digest = crate::digest::sha256(component);
        let kept = self.kept.clone();
        // It writes tens of megabytes: off the runtime's threads.
        let _kept = tokio::task::spawn_blocking(move || kept.keep(&digest, &compiled)).await;
    }
}
