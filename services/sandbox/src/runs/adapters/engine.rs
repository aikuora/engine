//! The Wasmtime engine of the project's components: its epoch advances at each tick, which is how
//! finely the clock cuts code that computes, and such code yields there, so it never holds a thread
//! the runs beside it need.

use std::time::Duration;

use wasmtime::{Config, Engine, Store, UpdateDeadline};

/// How often the engine's epoch advances.
const TICK: Duration = Duration::from_millis(10);

/// A new engine, whose epoch a thread advances until the engine is gone.
pub fn ticking() -> Result<Engine, wasmtime::Error> {
    let mut config = Config::new();
    config.epoch_interruption(true);
    let engine = Engine::new(&config)?;
    let weak = engine.weak();
    std::thread::spawn(move || {
        while let Some(engine) = weak.upgrade() {
            engine.increment_epoch();
            drop(engine);
            std::thread::sleep(TICK);
        }
    });
    Ok(engine)
}

/// Interrupts what runs in `store` at the first tick at which it is not `within` its time; before,
/// at each tick it goes on once the future `pause` gives ends, which reaches tokio's scheduler.
pub fn cut<T, P>(
    store: &mut Store<T>,
    within: impl Fn() -> bool + Send + Sync + 'static,
    pause: impl Fn() -> P + Send + Sync + 'static,
) where
    P: Future<Output = ()> + Send + 'static,
{
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |_| {
        Ok(if within() {
            UpdateDeadline::YieldCustom(1, Box::pin(pause()))
        } else {
            UpdateDeadline::Interrupt
        })
    });
}
