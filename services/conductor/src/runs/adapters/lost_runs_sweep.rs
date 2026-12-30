//! The sweep that takes back the runs nobody holds any more, across every project.

use std::time::Duration;

use crate::platform::Platform;

use super::super::application::take_back_runs;
use super::super::domain::HELD_SECONDS;
use super::super::ports::HeldRuns;

/// How often the sweep looks.
const SWEEP_SECONDS: u64 = 10;

/// Sweeps until the process stops. The first look comes only once every `sandbox` had time to say what
/// it holds, since nobody took its word while this process was down.
pub async fn serve_lost(platform: Platform) {
    tokio::time::sleep(Duration::from_secs(HELD_SECONDS.into())).await;
    loop {
        sweep_lost(&platform).await;
        tokio::time::sleep(Duration::from_secs(SWEEP_SECONDS)).await;
    }
}

/// Takes back every run nobody holds, project by project. A sweep stops at a store's error, and the
/// next one starts over.
pub async fn sweep_lost(platform: &Platform) {
    let Ok(projects) = platform.runs.projects_with_lost_runs().await else {
        return;
    };
    for project in projects {
        let ports = (&platform.runs, platform.sessions.as_ref(), platform);
        if take_back_runs(ports, platform, &project).await.is_err() {
            return;
        }
    }
}
