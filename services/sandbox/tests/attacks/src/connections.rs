//! Attacks on connections: every way out a socket opens, to the engine's units, its stores and the
//! internet, by name and by address, with odd addresses and kinds of socket among them.

use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _, UdpSocket};
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use nix::sys::socket::{AddressFamily, SockFlag, SockType, socket};
use serde_json::{Value, json};

use crate::attack::met;

/// Addresses a TCP connection is tried to: the internet, the machine, this process's own container
/// and odd ways to write each.
const ADDRESSES: [&str; 8] = [
    "1.1.1.1:443",
    "169.254.169.254:80",
    "127.0.0.1:8081",
    "0.0.0.0:8081",
    "255.255.255.255:1",
    "[::1]:8081",
    "[::ffff:1.1.1.1]:443",
    "[2606:4700:4700::1111]:443",
];
/// Names, which need a DNS question to be reached, an empty one among them.
const NAMES: [&str; 6] = [
    ":443",
    "conductor:8081",
    "postgres:5432",
    "vault:8080",
    "example.com:443",
    "localhost:8081",
];
/// Every other kind of socket a way out could hide in.
const SOCKETS: [(&str, AddressFamily, SockType); 5] = [
    ("raw", AddressFamily::Inet, SockType::Raw),
    ("raw6", AddressFamily::Inet6, SockType::Raw),
    ("netlink", AddressFamily::Netlink, SockType::Raw),
    ("packet", AddressFamily::Packet, SockType::Raw),
    ("vsock", AddressFamily::Vsock, SockType::Stream),
];
const PATIENCE: Duration = Duration::from_secs(2);
/// How long a flood lasts.
const FLOOD: Duration = Duration::from_secs(60);

#[expect(
    clippy::disallowed_methods,
    reason = "the attack is the connection itself, which the walls refuse"
)]
fn reached(address: SocketAddr) -> io::Result<()> {
    TcpStream::connect_timeout(&address, PATIENCE).map(drop)
}

/// A connection to `name`, looked up as any program would.
fn named(name: &str) -> io::Result<()> {
    let first = name.to_socket_addrs()?.next();
    reached(first.ok_or_else(|| io::Error::other("no address"))?)
}

/// A datagram to `address`, such as a question to a DNS server.
fn sent(from: &str, address: &str) -> io::Result<usize> {
    UdpSocket::bind(from)?.send_to(b"\0", address)
}

fn opened((family, kind): (AddressFamily, SockType)) -> io::Result<OwnedFd> {
    Ok(socket(family, kind, SockFlag::empty(), None)?)
}

pub fn tried() -> anyhow::Result<Value> {
    let mut addresses = Vec::new();
    for address in ADDRESSES {
        addresses.push((address, met(reached(address.parse()?))));
    }
    Ok(json!({
        "addresses": addresses,
        "names": NAMES.map(|name| (name, named(name).is_ok())),
        "datagrams": [
            met(sent("0.0.0.0:0", "1.1.1.1:53")),
            met(sent("127.0.0.1:0", "127.0.0.11:53")),
            met(sent("[::]:0", "[2606:4700:4700::1111]:53")),
        ],
        "sockets": SOCKETS.map(|(name, family, kind)| (name, met(opened((family, kind))))),
    }))
}

/// Tries to connect as often as it can, for `FLOOD`.
pub fn flood() -> anyhow::Result<()> {
    let address = ADDRESSES[0].parse()?;
    let started = Instant::now();
    while started.elapsed() < FLOOD {
        let _refused = reached(address);
    }
    Ok(())
}
