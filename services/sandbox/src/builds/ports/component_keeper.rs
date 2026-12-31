use std::future::Future;

/// Keeps a component as the build compiled it, so the version's first run loads it instead of
/// compiling it again.
pub trait ComponentKeeper<C>: Send + Sync {
    /// Keeps `compiled`, which is `component` compiled. It never fails the build: a run compiles
    /// what was not kept.
    fn keep(&self, component: &[u8], compiled: C) -> impl Future<Output = ()> + Send;
}
