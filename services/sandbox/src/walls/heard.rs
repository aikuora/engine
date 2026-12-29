//! What the warden does with each refused call: a thread refuses and counts it, and another tells
//! the main process, the first at once and later ones together every few seconds, so a flood of
//! them costs the main process and the record no more than a few.

use std::io::{self, Write as _};
use std::os::fd::RawFd;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use super::filter::refused;
use super::tally::Tally;

/// How long later refusals wait to be told together.
const TOGETHER: Duration = Duration::from_secs(5);
/// How long the next refused call waits for its answer after one. The caller waits meanwhile, so a
/// flood takes little of the processor from other projects; no normal work has a call refused.
const PACE: Duration = Duration::from_millis(1);

/// The refusals counted and not told yet, and what wakes the thread that tells them.
#[derive(Default)]
struct Counted {
    tally: Mutex<Tally>,
    any: Condvar,
}

/// The warden's hearing: both threads, which must start before the warden makes the namespaces,
/// since after that it may start none.
pub struct Hearing {
    listener: Sender<RawFd>,
    counted: Arc<Counted>,
}

impl Hearing {
    pub fn start() -> Self {
        let (listener, given) = channel();
        let counted = Arc::new(Counted::default());
        let (hears, tells) = (Arc::clone(&counted), Arc::clone(&counted));
        thread::spawn(move || hear(&given, &hears));
        thread::spawn(move || {
            loop {
                tell_next(&tells);
                thread::sleep(TOGETHER);
            }
        });
        Self { listener, counted }
    }

    /// Hears the calls the filter of `listener` refuses, from now on.
    pub fn listen(&self, listener: RawFd) -> anyhow::Result<()> {
        Ok(self.listener.send(listener)?)
    }

    /// Tells what is counted and not told yet, once no process inside is left.
    pub fn finish(&self) {
        tell(&std::mem::take(&mut *lock(&self.counted.tally)));
    }
}

fn lock(tally: &Mutex<Tally>) -> std::sync::MutexGuard<'_, Tally> {
    // A count is whole whatever its holder met.
    tally.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Refuses and counts every call the filter refuses, until the warden ends.
fn hear(given: &Receiver<RawFd>, counted: &Counted) {
    let Ok(listener) = given.recv() else {
        return;
    };
    loop {
        // It fails when the caller ended first, which leaves nothing to count.
        if let Ok(tried) = refused(listener) {
            lock(&counted.tally).add(tried, 1);
            counted.any.notify_one();
        }
        thread::sleep(PACE);
    }
}

/// Waits until a refusal is counted, and tells every one there is.
fn tell_next(counted: &Counted) {
    let tally = lock(&counted.tally);
    let waited = counted.any.wait_while(tally, |tally| tally.is_empty());
    let mut tally = waited.unwrap_or_else(PoisonError::into_inner);
    let told = std::mem::take(&mut *tally);
    drop(tally);
    tell(&told);
}

/// Writes `tally` for the main process; if it is gone, the container is ending.
fn tell(tally: &Tally) {
    let mut output = io::stdout().lock();
    let _told = output
        .write_all(tally.lines().as_bytes())
        .and_then(|()| output.flush());
}
