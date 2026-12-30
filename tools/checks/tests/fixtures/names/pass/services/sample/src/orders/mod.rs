//! Orders. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
mod service;
#[cfg(test)]
mod tests;

pub use adapters::order_routes::router;
pub use service::Orders;
