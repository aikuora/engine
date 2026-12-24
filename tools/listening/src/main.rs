//! `listening <port>...`: exits 0 when something in this container listens on each port, and 1 when
//! nothing does on one, or none is given. The health checks of the engine's images run it inside
//! each container, which has no shell to ask with. It reads what the kernel tells of the container's
//! own ports, so it opens no connection.

use std::process::ExitCode;

/// Where Linux lists this network's TCP sockets, over IPv4 and IPv6.
const TABLES: [&str; 2] = ["/proc/net/tcp", "/proc/net/tcp6"];
/// How those tables write the state of a socket that listens.
const LISTENS: &str = "0A";

fn main() -> ExitCode {
    let tables = TABLES.map(|table| std::fs::read_to_string(table).unwrap_or_default());
    let open: Vec<u16> = tables.iter().flat_map(|table| listened(table)).collect();
    let mut asked = std::env::args().skip(1).peekable();
    let some = asked.peek().is_some();
    if some && asked.all(|port| port.parse().is_ok_and(|port| open.contains(&port))) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The ports `table` says something listens on: each line is a number, the local address and port in
/// hexadecimal, the remote ones, the state, and more.
fn listened(table: &str) -> impl Iterator<Item = u16> {
    table.lines().filter_map(|line| {
        let mut fields = line.split_whitespace().skip(1);
        let (local, state) = (fields.next()?, fields.nth(1)?);
        let (_, port) = local.rsplit_once(':')?;
        (state == LISTENS).then(|| u16::from_str_radix(port, 16).ok())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A container's table: it listens on 8080 and 5432, and has a connection from 8081.
    const TABLE: &str = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000 10001        0 1 1
   1: 0100007F:1F91 0100007F:C350 01 00000000:00000000 00:00000000 00000000 10001        0 2 1
   2: 00000000000000000000000000000000:1538 00000000000000000000000000000000:0000 0A 00000000 0 3
";

    #[test]
    fn only_the_ports_something_listens_on_count() {
        assert_eq!(listened(TABLE).collect::<Vec<_>>(), [8080, 5432]);
        assert_eq!(listened("").count(), 0);
    }
}
