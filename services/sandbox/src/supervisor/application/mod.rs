//! Supervising: asking which projects have work and starting a process for each that has none, and
//! reporting what the walls around those processes refused.

use protocol::{RefusedAttempt, RefusedAttempts};

use crate::walls::Tally;

use super::domain::to_start;
use super::ports::{AttemptRecord, PortError, WorkIndex, Workers};

/// The ports supervising needs, apart so the use case takes them as one.
pub struct Ports<I, W, R> {
    pub index: I,
    pub workers: W,
    pub record: R,
}

/// One round: starts a process for each project with work and none running; how many it started.
/// One that does not start keeps no other from starting, and its error is given once all were tried.
pub async fn supervise<I: WorkIndex, W: Workers, R>(
    ports: &mut Ports<I, W, R>,
) -> Result<usize, PortError> {
    let with_work = ports.index.projects_with_work().await?;
    let running = ports.workers.running();
    let chosen = to_start(&with_work, &running);
    let mut outcome = Ok(chosen.len());
    for project in &chosen {
        if let Err(error) = ports.workers.start(project).await {
            outcome = Err(error);
        }
    }
    outcome
}

/// Reports what was refused since the last report, by project. What `conductor` did not take is kept
/// and reported again, so an attempt may be counted twice, when only the answer was lost, and is
/// never missed.
pub async fn report<I, W: Workers, R: AttemptRecord>(ports: &mut Ports<I, W, R>) {
    for (project, refused) in ports.workers.refused() {
        let attempts = attempts(refused.clone());
        if ports.record.record(&project, &attempts).await.is_err() {
            ports.workers.keep(project, refused);
        }
    }
}

/// `refused` as the work contract takes it. It names fewer kinds than a report may, since Linux has
/// fewer calls.
fn attempts(refused: Tally) -> RefusedAttempts {
    let attempts = refused
        .into_iter()
        .map(|(tried, count)| RefusedAttempt { tried, count });
    RefusedAttempts {
        attempts: attempts.collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::future::{Future, ready};
    use std::sync::Mutex;

    use super::*;

    struct FakeIndex(Vec<String>);

    impl WorkIndex for FakeIndex {
        fn projects_with_work(
            &self,
        ) -> impl Future<Output = Result<Vec<String>, PortError>> + Send {
            ready(Ok(self.0.clone()))
        }
    }

    /// Workers that run until told they exited.
    #[derive(Default)]
    struct FakeWorkers {
        alive: BTreeSet<String>,
        started: Vec<String>,
        refused: BTreeMap<String, Tally>,
        /// The projects whose process does not start.
        broken: BTreeSet<String>,
    }

    /// A record that takes nothing while it is down.
    #[derive(Default)]
    struct FakeRecord {
        down: bool,
        taken: Mutex<Vec<(String, RefusedAttempts)>>,
    }

    impl AttemptRecord for FakeRecord {
        fn record(
            &self,
            project: &str,
            refused: &RefusedAttempts,
        ) -> impl Future<Output = Result<(), PortError>> + Send {
            let taken = (project.to_owned(), refused.clone());
            ready(if self.down {
                Err(PortError("down".to_owned()))
            } else {
                self.taken.lock().unwrap().push(taken);
                Ok(())
            })
        }
    }

    impl Workers for FakeWorkers {
        fn running(&mut self) -> BTreeSet<String> {
            self.alive.clone()
        }

        fn start(&mut self, project: &str) -> impl Future<Output = Result<(), PortError>> + Send {
            if self.broken.contains(project) {
                return ready(Err(PortError(format!("{project} did not start"))));
            }
            self.alive.insert(project.to_owned());
            self.started.push(project.to_owned());
            ready(Ok(()))
        }

        fn refused(&mut self) -> BTreeMap<String, Tally> {
            std::mem::take(&mut self.refused)
        }

        fn keep(&mut self, project: String, refused: Tally) {
            self.refused.insert(project, refused);
        }
    }

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    #[tokio::test]
    async fn a_project_is_started_again_only_once_its_process_exited() {
        let mut ports = Ports {
            index: FakeIndex(vec![FIRST.to_owned(), SECOND.to_owned()]),
            workers: FakeWorkers::default(),
            record: FakeRecord::default(),
        };
        assert_eq!(supervise(&mut ports).await.unwrap(), 2);
        assert_eq!(supervise(&mut ports).await.unwrap(), 0);
        ports.workers.alive.remove(FIRST);
        assert_eq!(supervise(&mut ports).await.unwrap(), 1);
        assert_eq!(ports.workers.started, [FIRST, SECOND, FIRST]);
    }

    #[tokio::test]
    async fn a_project_whose_process_does_not_start_keeps_no_other_from_starting() {
        let mut ports = Ports {
            index: FakeIndex(vec![FIRST.to_owned(), SECOND.to_owned()]),
            workers: FakeWorkers::default(),
            record: FakeRecord::default(),
        };
        ports.workers.broken.insert(FIRST.to_owned());
        let error = supervise(&mut ports).await.unwrap_err();
        assert_eq!(error.to_string(), format!("{FIRST} did not start"));
        assert_eq!(ports.workers.started, [SECOND]);
    }

    #[tokio::test]
    async fn what_was_refused_is_reported_once_the_record_takes_it_and_never_again() {
        let mut refused = Tally::default();
        refused.add("connection.tcp_ipv4".to_owned(), 3);
        let mut ports = Ports {
            index: FakeIndex(Vec::new()),
            workers: FakeWorkers::default(),
            record: FakeRecord {
                down: true,
                ..FakeRecord::default()
            },
        };
        ports.workers.keep(FIRST.to_owned(), refused);
        report(&mut ports).await;
        ports.record.down = false;
        report(&mut ports).await;
        report(&mut ports).await;
        let expected = RefusedAttempts {
            attempts: vec![RefusedAttempt {
                tried: "connection.tcp_ipv4".to_owned(),
                count: 3,
            }],
        };
        assert_eq!(
            *ports.record.taken.lock().unwrap(),
            [(FIRST.to_owned(), expected)]
        );
    }
}
