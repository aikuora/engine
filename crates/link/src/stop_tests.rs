use std::convert::Infallible;
use std::io::Write as _;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::routing::get;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::*;

/// Far under `UNDER_WAY_LIMIT`: what ends within it waited on nothing.
const AT_ONCE: Duration = Duration::from_millis(500);
const ASKED: &str = "HTTP/1.1\r\nhost: here\r\n\r\n";

/// A raw connection to a test's own server, as a client that keeps it open, or sends nothing.
#[expect(
    clippy::disallowed_methods,
    reason = "the tests reach their own listener"
)]
async fn connected(address: std::net::SocketAddr) -> TcpStream {
    TcpStream::connect(address).await.unwrap()
}

/// `router` served until its stop, with where it listens and what tells it.
async fn served(
    router: Router,
) -> (
    std::net::SocketAddr,
    watch::Sender<bool>,
    JoinHandle<io::Result<()>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (tell, stop) = Stop::new();
    let ended = tokio::spawn(async move { stop.serve(listener, router).await });
    (address, tell, ended)
}

/// What `ended` says, which must come at once.
async fn at_once(ended: JoinHandle<io::Result<()>>) {
    let ended = tokio::time::timeout(AT_ONCE, ended).await;
    ended.expect("it still serves").unwrap().unwrap();
}

/// A route that answers once the test lets it, and says when a request reached it.
fn held() -> (Router, Arc<Notify>, Arc<Notify>) {
    let (reached, let_go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (arrived, waits) = (Arc::clone(&reached), Arc::clone(&let_go));
    let route = get(move || async move {
        arrived.notify_one();
        waits.notified().await;
        "answered"
    });
    (Router::new().route("/held", route), reached, let_go)
}

#[tokio::test]
async fn a_request_under_way_gets_its_answer_and_no_other_is_taken() {
    let (router, reached, let_go) = held();
    let (address, tell, ended) = served(router).await;
    let mut client = connected(address).await;
    let request = format!("GET /held {ASKED}");
    client.write_all(request.as_bytes()).await.unwrap();
    reached.notified().await;

    tell.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!ended.is_finished());
    #[expect(
        clippy::disallowed_methods,
        reason = "the tests reach their own listener"
    )]
    let refused = TcpStream::connect(address).await;
    assert!(refused.is_err());

    let_go.notify_one();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(answer.ends_with("answered"), "{answer}");
    at_once(ended).await;
}

#[tokio::test]
async fn an_event_stream_and_connections_with_no_request_hold_nothing() {
    let stream = || async {
        let first = futures_util::stream::once(async { Ok(Bytes::from("data: 1\n\n")) });
        let body = first.chain(futures_util::stream::pending::<Result<Bytes, Infallible>>());
        (
            [("content-type", "text/event-stream")],
            Body::from_stream(body),
        )
    };
    let router = Router::new().route("/events", get(stream));
    let (address, tell, ended) = served(router.route("/", get(|| async { "ok" }))).await;
    let mut events = connected(address).await;
    let request = format!("GET /events {ASKED}");
    events.write_all(request.as_bytes()).await.unwrap();
    let mut seen = String::new();
    while !seen.contains("data: 1") {
        let mut piece = [0; 1024];
        let read = events.read(&mut piece).await.unwrap();
        seen.push_str(std::str::from_utf8(&piece[..read]).unwrap());
    }
    let _silent = connected(address).await;
    let mut kept = connected(address).await;
    kept.write_all(format!("GET / {ASKED}").as_bytes())
        .await
        .unwrap();
    assert!(kept.read(&mut [0; 1024]).await.unwrap() > 0);

    tell.send(true).unwrap();
    at_once(ended).await;
    // The stream ended whole, with its last chunk, so its client reads an end and not a failure.
    let mut rest = String::new();
    events.read_to_string(&mut rest).await.unwrap();
    assert!(rest.ends_with("0\r\n\r\n"), "{rest}");
}

/// The programs of the next test, each told apart by this variable: the test runs itself again as
/// each one, because a signal reaches the whole process.
const PROGRAM: &str = "LINK_STOP_PROGRAM";

/// Runs as the program `name` names, and never returns from it.
fn program(name: &str) {
    let ended: io::Result<()> = run(|stop| async move {
        writeln!(io::stdout(), "runs")?;
        if name == "listens" {
            stop.told().await;
            return Ok(());
        }
        // Neither looks at its stop, and a blocking task of its own outlives each.
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_secs(20)));
        if name == "deaf" {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            stop.serve(listener, Router::new()).await?;
        }
        pending().await
    });
    std::process::exit(i32::from(ended.is_err()));
}

#[test]
fn a_program_ends_by_itself_at_sigterm_and_within_its_limit() {
    if let Ok(name) = std::env::var(PROGRAM) {
        program(&name);
    }
    for (name, least, most) in [
        ("listens", Duration::ZERO, AT_ONCE),
        ("starting", Duration::ZERO, AT_ONCE),
        ("deaf", UNDER_WAY_LIMIT, UNDER_WAY_LIMIT + AT_ONCE),
    ] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("stop::tests::a_program_ends_by_itself_at_sigterm_and_within_its_limit")
            .env(PROGRAM, name)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::io::BufReader::new(child.stdout.take().unwrap());
        let runs = std::io::BufRead::lines(said).any(|line| line.unwrap().contains("runs"));
        assert!(runs);
        let asked = Instant::now();
        let told = std::process::Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(told.success());
        let status = child.wait().unwrap();
        let took = asked.elapsed();
        assert!(status.success(), "{name}: {status}");
        assert!(took >= least && took < most, "{name} took {took:?}");
    }
}
