//! The signed request an opening spends.

use protocol::REQUEST_LEEWAY_SECONDS;

use crate::ids::lowercase_uuid;

/// The signed request an opening spends: its id, and the moment, in seconds since the Unix epoch,
/// past which no check accepts it, its expiry and the checks' leeway, after which vault forgets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spending {
    /// The request's `jti`, in lowercase.
    pub jti: String,
    pub until: i64,
}

impl Spending {
    /// `None` when `jti` is not a UUID.
    pub fn new(jti: &str, expires: i64) -> Option<Self> {
        lowercase_uuid(jti).map(|jti| Self {
            jti,
            until: expires.saturating_add(REQUEST_LEEWAY_SECONDS),
        })
    }
}
