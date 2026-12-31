//! The settings of every Wasmtime engine a project's components are compiled for or run in. They
//! are the same for all of them, so what a build compiles is what a run loads.

use wasmtime::Config;

/// Those settings: the clock can stop code that computes.
pub fn settings() -> Config {
    let mut config = Config::new();
    config.epoch_interruption(true);
    config
}
