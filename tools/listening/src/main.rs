//! `listening <port>...`: exits 0 when something on this machine accepts a connection on each port,
//! and 1 when one refuses or stays silent. The health checks of the engine's images run it inside
//! each container, which has no shell to ask with.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

/// How long one port may take to accept.
const LIMIT: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    let ports: Vec<String> = std::env::args().skip(1).collect();
    if !ports.is_empty() && ports.iter().all(|port| accepts(port)) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Whether something accepts a connection on `port` of the loopback; a text that is no port is one
/// nobody listens on.
fn accepts(port: &str) -> bool {
    port.parse().is_ok_and(|port: u16| {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        TcpStream::connect_timeout(&address, LIMIT).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn a_port_accepts_only_while_something_listens_on_it() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        assert!(accepts(&port));
        drop(listener);
        assert!(!accepts(&port));
        assert!(!accepts("http"));
    }
}
