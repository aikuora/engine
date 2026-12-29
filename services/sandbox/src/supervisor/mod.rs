//! The supervisor: `sandbox`'s main process asks `conductor` which projects have work and starts one
//! process per project, `sandbox project <id>`, so no two projects' runs or builds share a process,
//! its memory or its folder. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::conductor::{ConductorIndex, ConductorRecord};
pub use adapters::processes::{CONDUCTOR_SOCKET, EGRESS_SOCKET, Lodging, PROVEN, Processes, Units};
pub use application::{Ports, report, supervise};
pub use domain::users;
