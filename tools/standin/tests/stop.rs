//! The program itself, told to stop as its container is.

use std::io::{BufRead as _, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// With no request under way both ports end at once: one that was not told would hold the program
/// until its limit.
const AT_ONCE: Duration = Duration::from_secs(1);

#[test]
fn it_ends_by_itself_at_sigterm() {
    let mut standin = Command::new(env!("CARGO_BIN_EXE_standin"))
        .env("STANDIN_PROVIDER_ADDRESS", "127.0.0.1:0")
        .env("STANDIN_CONTROL_ADDRESS", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(standin.stdout.take().unwrap()).lines();
    assert!(said.any(|line| line.unwrap() == "ready"));
    let asked = Instant::now();
    let told = Command::new("kill")
        .args(["-TERM", &standin.id().to_string()])
        .status()
        .unwrap();
    assert!(told.success());
    let status = standin.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(asked.elapsed() < AT_ONCE, "{:?}", asked.elapsed());
}
