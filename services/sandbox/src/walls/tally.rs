//! How many times each kind of attempt was refused: what a warden counts and tells the main process,
//! one line per kind on its standard output, and what the main process adds up until `conductor`
//! records it.

use std::collections::BTreeMap;
#[cfg(any(target_os = "linux", test))]
use std::fmt::Write as _;

/// Each kind of attempt not told yet, by the code the record names it with, and how many times it
/// was refused.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tally(BTreeMap<String, u32>);

impl Tally {
    /// Adds `count` refusals of `tried`; past what a report can say, it stays at its most.
    pub fn add(&mut self, tried: String, count: u32) {
        let counted = self.0.entry(tried).or_default();
        *counted = counted.saturating_add(count);
    }

    #[cfg(any(target_os = "linux", test))]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One line per kind: its code, a space and its count.
    #[cfg(any(target_os = "linux", test))]
    pub fn lines(&self) -> String {
        let mut lines = String::new();
        for (tried, count) in &self.0 {
            // Writing to a string never fails.
            let _written = writeln!(lines, "{tried} {count}");
        }
        lines
    }

    /// Adds what `line`, one of `lines`, says; a line of any other form says nothing.
    pub fn read(&mut self, line: &str) {
        if let Some((tried, count)) = line.split_once(' ')
            && let Ok(count) = count.parse()
        {
            self.add(tried.to_owned(), count);
        }
    }
}

impl IntoIterator for Tally {
    type Item = (String, u32);
    type IntoIter = std::collections::btree_map::IntoIter<String, u32>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_warden_counted_is_read_back_and_added_up() {
        let mut counted = Tally::default();
        counted.add("connection.tcp_ipv4".to_owned(), 2);
        counted.add("system_call.ptrace".to_owned(), 1);
        counted.add("connection.tcp_ipv4".to_owned(), 1);
        assert_eq!(
            counted.lines(),
            "connection.tcp_ipv4 3\nsystem_call.ptrace 1\n"
        );
        let mut read = Tally::default();
        for line in counted.lines().lines().chain(counted.lines().lines()) {
            read.read(line);
        }
        let all: Vec<(String, u32)> = read.into_iter().collect();
        assert_eq!(
            all,
            [
                ("connection.tcp_ipv4".to_owned(), 6),
                ("system_call.ptrace".to_owned(), 2)
            ]
        );
    }

    #[test]
    fn a_line_of_another_form_says_nothing_and_a_count_never_wraps() {
        let mut tally = Tally::default();
        for line in ["", "connection.tcp_ipv4", "connection.tcp_ipv4 many"] {
            tally.read(line);
        }
        assert!(tally.is_empty());
        tally.add("system_call.ptrace".to_owned(), u32::MAX);
        tally.add("system_call.ptrace".to_owned(), 5);
        assert_eq!(tally.lines(), format!("system_call.ptrace {}\n", u32::MAX));
    }
}
