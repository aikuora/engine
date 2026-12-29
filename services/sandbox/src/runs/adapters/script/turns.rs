//! The CPUs a project's scripts compute on: at most a quarter of the machine's, taken by turns of one
//! tick of the engine, so however many scripts compute without end, the calls of other projects have
//! the rest. A script that waits for a tool takes no turn meanwhile.

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// How many parts of the machine's CPUs a project's scripts take one of.
const PART: usize = 4;

/// The turns of one project's scripts.
#[derive(Clone)]
pub struct Turns(Arc<Semaphore>);

impl Turns {
    /// The turns of a machine with `cpus`.
    pub fn of(cpus: usize) -> Self {
        Self(Arc::new(Semaphore::new((cpus / PART).max(1))))
    }

    /// Those of this machine, as this process may use it.
    pub fn here() -> Self {
        Self::of(std::thread::available_parallelism().map_or(1, usize::from))
    }

    /// The place of one script among them, which holds none yet.
    pub fn place(&self) -> Place {
        Place {
            turns: self.clone(),
            held: Arc::default(),
        }
    }
}

/// One script's place: the turn it holds while it computes.
#[derive(Clone)]
pub struct Place {
    turns: Turns,
    held: Arc<Mutex<Option<OwnedSemaphorePermit>>>,
}

impl Place {
    /// Leaves the turn held, if one is, for the script that has waited the longest.
    pub fn leave(&self) {
        self.hold(None);
    }

    /// Resolves once this script has a turn, after those that waited before it.
    pub async fn take(&self) {
        self.leave();
        // It fails only once closed, which nothing does.
        self.hold(Arc::clone(&self.turns.0).acquire_owned().await.ok());
    }

    fn hold(&self, turn: Option<OwnedSemaphorePermit>) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = turn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `future` ends without waiting.
    async fn at_once(future: &mut (impl Future + Unpin)) -> bool {
        tokio::select! {
            biased;
            _ = future => true,
            () = std::future::ready(()) => false,
        }
    }

    #[tokio::test]
    async fn at_most_a_quarter_of_the_cpus_compute_scripts_and_at_least_one() {
        for (cpus, most) in [(1, 1), (4, 1), (7, 1), (8, 2), (64, 16)] {
            let turns = Turns::of(cpus);
            assert_eq!(turns.0.available_permits(), most, "{cpus}");
        }
    }

    #[tokio::test]
    async fn a_script_that_takes_its_next_turn_goes_after_those_that_wait() {
        let turns = Turns::of(1);
        let (first, second) = (turns.place(), turns.place());
        first.take().await;
        let mut waiting = Box::pin(second.take());
        assert!(!at_once(&mut waiting).await);
        let mut again = Box::pin(first.take());
        assert!(!at_once(&mut again).await);
        assert!(at_once(&mut waiting).await);
        second.leave();
        assert!(at_once(&mut again).await);
    }
}
