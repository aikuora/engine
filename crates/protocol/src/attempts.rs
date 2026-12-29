//! The wire types of the attempts the walls around a project's process refused, which `sandbox`
//! counts by what was tried and `conductor` records.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The most kinds of refused attempt one report names.
pub const ATTEMPTS_MAX: usize = 512;
/// The longest code of what was tried, in characters.
pub const TRIED_MAX_CHARS: usize = 64;

/// What the walls around one project's process refused since the last report, each kind once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"attempts": [
    {"tried": "connection.tcp_ipv4", "count": 3},
    {"tried": "system_call.ptrace", "count": 1}
]})))]
pub struct RefusedAttempts {
    #[schema(min_items = 1, max_items = 512)]
    pub attempts: Vec<RefusedAttempt>,
}

/// One kind of attempt and how many times it was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"tried": "connection.udp_ipv4", "count": 1})))]
pub struct RefusedAttempt {
    /// What was tried: a connection outside, by its kind and never its address, or a call to Linux,
    /// by its name.
    #[schema(max_length = 64, pattern = "^(connection|system_call)\\.[a-z0-9_]+$")]
    pub tried: String,
    #[schema(minimum = 1)]
    pub count: u32,
}

impl RefusedAttempts {
    /// Whether the report is one the contract allows, which its reader checks before it trusts it.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (1..=ATTEMPTS_MAX).contains(&self.attempts.len())
            && self
                .attempts
                .iter()
                .all(|attempt| attempt.count > 0 && is_tried(&attempt.tried))
    }
}

/// Whether `text` is a code of what was tried, as the contract writes it.
fn is_tried(text: &str) -> bool {
    text.len() <= TRIED_MAX_CHARS
        && text
            .strip_prefix("connection.")
            .or_else(|| text.strip_prefix("system_call."))
            .is_some_and(|name| {
                !name.is_empty()
                    && name.bytes().all(|byte| {
                        byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit()
                    })
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(tried: &str, count: u32) -> RefusedAttempts {
        RefusedAttempts {
            attempts: vec![RefusedAttempt {
                tried: tried.to_owned(),
                count,
            }],
        }
    }

    #[test]
    fn a_report_names_what_was_tried_by_its_code_and_how_many_times() {
        assert!(report("connection.tcp_ipv4", 1).is_valid());
        assert!(report("system_call.clone3", u32::MAX).is_valid());
        let long = format!("system_call.{}", "a".repeat(TRIED_MAX_CHARS));
        for tried in [
            "",
            "connection.",
            "file.passwd",
            "connection.10.0.0.1",
            "system_call.Ptrace",
            long.as_str(),
        ] {
            assert!(!report(tried, 1).is_valid(), "{tried}");
        }
        assert!(!report("connection.tcp_ipv4", 0).is_valid());
    }

    #[test]
    fn a_report_names_at_least_one_attempt_and_at_most_its_limit() {
        let many = |count| RefusedAttempts {
            attempts: vec![report("system_call.ptrace", 1).attempts.remove(0); count],
        };
        assert!(!many(0).is_valid());
        assert!(many(ATTEMPTS_MAX).is_valid());
        assert!(!many(ATTEMPTS_MAX + 1).is_valid());
    }
}
