//! What the warden does with each refused call. One thread reads and counts them as they come, so a
//! caller that ends at once is counted all the same; one answers them, at a pace; and one tells the
//! main process, the first at once and later ones together every few seconds, so a flood of them
//! costs the main process and the record no more than a few.

use std::io::{self, Write as _};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::wait::{Id, WaitPidFlag, WaitStatus, waitid};
use nix::unistd::Pid;

use super::filter::{Refused, UNKNOWN, next, refuse};
use super::tally::Tally;

/// How long later refusals wait to be told together.
const TOGETHER: Duration = Duration::from_secs(5);
/// How long the next refused call waits for its answer after one. The caller waits meanwhile, so a
/// flood takes little of the processor from other projects; no normal work has a call refused.
const PACE: Duration = Duration::from_millis(1);
/// How many calls may be read and not answered yet; the ones past them wait to be read.
const UNANSWERED: usize = 1024;
/// How long without another call read says, once no process inside is left to call, that every one
/// was.
const SETTLED: Duration = Duration::from_millis(50);
/// The longest wait for that, far past what the calls that can wait at once take to be read.
const SETTLED_MOST: Duration = Duration::from_secs(10);

/// The refusals counted and not told yet, and what wakes the thread that tells them.
struct Counted {
    /// None once the last were told: what fails to be read from then on is no call.
    tally: Mutex<Option<Tally>>,
    any: Condvar,
    /// Set once no process inside is left: no one waits for an answer any more.
    over: AtomicBool,
    /// How many calls were read.
    read: AtomicU64,
}

impl Counted {
    fn tally(&self) -> MutexGuard<'_, Option<Tally>> {
        // A count is whole whatever its holder met.
        self.tally.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, tried: String) {
        if let Some(tally) = self.tally().as_mut() {
            tally.add(tried, 1);
        }
        self.read.fetch_add(1, Ordering::Relaxed);
        self.any.notify_one();
    }
}

/// The warden's hearing: its threads, which must start before the warden makes the namespaces,
/// since after that it may start none.
pub struct Hearing {
    /// Where the thread that reads and the one that answers get the listener from.
    reads: Sender<(RawFd, Pid)>,
    answers: Sender<RawFd>,
    counted: Arc<Counted>,
}

impl Hearing {
    pub fn start() -> Self {
        let counted = Arc::new(Counted {
            tally: Mutex::new(Some(Tally::default())),
            any: Condvar::new(),
            over: AtomicBool::new(false),
            read: AtomicU64::new(0),
        });
        let (reads, read) = channel();
        let (answers, answered) = channel();
        let (unanswered, waiting) = sync_channel(UNANSWERED);
        let counting = Arc::clone(&counted);
        thread::spawn(move || hear(&read, &unanswered, &counting));
        let pacing = Arc::clone(&counted);
        thread::spawn(move || answer(&answered, &waiting, &pacing));
        let telling = Arc::clone(&counted);
        thread::spawn(move || {
            loop {
                tell_next(&telling);
                thread::sleep(TOGETHER);
            }
        });
        Self {
            reads,
            answers,
            counted,
        }
    }

    /// Hears the calls the filter of `listener` refuses, from now on, while the first process inside,
    /// `first`, runs.
    pub fn listen(&self, listener: RawFd, first: Pid) -> anyhow::Result<()> {
        self.reads.send((listener, first))?;
        self.answers.send(listener)?;
        Ok(())
    }

    /// Tells what is counted and not told yet, once no process inside is left but the first and
    /// every call they made was read.
    pub fn finish(&self) {
        self.counted.over.store(true, Ordering::Relaxed);
        let since = Instant::now();
        let mut read = None;
        while since.elapsed() < SETTLED_MOST {
            let now = self.counted.read.load(Ordering::Relaxed);
            if read.replace(now) == Some(now) {
                break;
            }
            thread::sleep(SETTLED);
        }
        let mut tally = self.counted.tally();
        tell(&tally.take().unwrap_or_default());
    }
}

/// Reads and counts every call the filter refuses, until the warden or the process `first` ends.
fn hear(given: &Receiver<(RawFd, Pid)>, unanswered: &SyncSender<Refused>, counted: &Counted) {
    let Ok((listener, first)) = given.recv() else {
        return;
    };
    loop {
        if let Ok(refused) = next(listener) {
            counted.add(refused.tried.clone());
            if unanswered.send(refused).is_err() {
                return;
            }
            continue;
        }
        // Either the kernel took a call back with its caller, and says only that there was one, or
        // no process has the filter any more, and there was none.
        thread::sleep(PACE);
        if ended(first) {
            return;
        }
        counted.add(UNKNOWN.to_owned());
    }
}

/// Whether the process `first` ended, which leaves it to be waited for.
fn ended(first: Pid) -> bool {
    let looked = WaitPidFlag::WEXITED | WaitPidFlag::WNOHANG | WaitPidFlag::WNOWAIT;
    !matches!(waitid(Id::Pid(first), looked), Ok(WaitStatus::StillAlive))
}

/// Answers each call read, one for each `PACE`.
fn answer(given: &Receiver<RawFd>, waiting: &Receiver<Refused>, counted: &Counted) {
    let Ok(listener) = given.recv() else {
        return;
    };
    for refused in waiting {
        refuse(listener, &refused);
        if !counted.over.load(Ordering::Relaxed) {
            thread::sleep(PACE);
        }
    }
}

/// Waits until a refusal is counted, and tells every one there is.
fn tell_next(counted: &Counted) {
    let none = |tally: &mut Option<Tally>| tally.as_ref().is_none_or(Tally::is_empty);
    let waited = counted.any.wait_while(counted.tally(), none);
    let mut tally = waited.unwrap_or_else(PoisonError::into_inner);
    if let Some(tally) = tally.as_mut() {
        tell(&std::mem::take(tally));
    }
}

/// Writes `tally` for the main process, while its caller holds the count, so the warden never ends
/// with some taken and not written; if the main process is gone, the container is ending.
fn tell(tally: &Tally) {
    let mut output = io::stdout().lock();
    let _told = output
        .write_all(tally.lines().as_bytes())
        .and_then(|()| output.flush());
}
