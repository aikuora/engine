//! `standin`: the stand-in system, as a program. It answers any connector's calls on
//! `STANDIN_PROVIDER_ADDRESS` and tells what it received on `STANDIN_CONTROL_ADDRESS`; it prints
//! where it listens, then `ready`, and serves until stopped.

use std::io::Write as _;

use anyhow::Context as _;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let system = bound("STANDIN_PROVIDER_ADDRESS", "0.0.0.0:8080").await?;
    let control = bound("STANDIN_CONTROL_ADDRESS", "0.0.0.0:8081").await?;
    let (at, told) = (system.local_addr()?, control.local_addr()?);
    writeln!(
        std::io::stdout(),
        "listening provider={at} control={told}\nready"
    )?;
    Ok(standin::serve(system, control).await?)
}

/// A listener on the address the variable `name` gives, or on `default` when it is unset.
async fn bound(name: &str, default: &str) -> anyhow::Result<TcpListener> {
    let address = std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let listener = TcpListener::bind(&address).await;
    listener.with_context(|| format!("{name}: cannot listen on {address}"))
}
