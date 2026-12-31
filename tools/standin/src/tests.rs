//! Both ports, over HTTP, as `egress` and a test reach them.

use link::{Link, Outgoing, Stop};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::serve;
use crate::store::ITEM_MAX_BYTES;

/// The credential every request here carries, as `egress` sends a connector's.
const CREDENTIAL: &str = "a-connectors-credential";

/// The provider port and the control port of a stand-in of its own.
async fn running() -> (Link, Link) {
    let system = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let control = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let of = |listener: &TcpListener| {
        Link::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap()
    };
    let links = (of(&system), of(&control));
    tokio::spawn(serve(system, control, Stop::never()));
    links
}

/// The status and the body `link` answers `method path` with.
async fn ask(link: &Link, method: &str, path: &str, body: &str) -> (u16, String) {
    let outgoing = Outgoing {
        method,
        path,
        bearer: Some(CREDENTIAL),
        body: (!body.is_empty()).then(|| body.as_bytes().to_vec()),
    };
    let answer = link.send_idempotent(outgoing, "step").await.unwrap();
    (answer.status, String::from_utf8(answer.body).unwrap())
}

/// The same, with the body as JSON.
async fn told(link: &Link, method: &str, path: &str, body: &str) -> (u16, Value) {
    let (status, body) = ask(link, method, path, body).await;
    (status, serde_json::from_str(&body).unwrap())
}

#[tokio::test]
async fn an_item_is_posted_read_changed_and_deleted() {
    let (system, _) = running().await;
    let ada = json!({"id": 1, "name": "Ada", "stage": "new"});
    let won = json!({"id": 1, "name": "Ada", "stage": "won"});
    let bob = json!({"id": 1, "name": "Bob"});
    let posted = r#"{"name":"Ada","stage":"new"}"#;
    for (method, path, body, answer) in [
        ("GET", "/leads", "", (200, json!([]))),
        ("POST", "/leads", posted, (201, ada.clone())),
        ("GET", "/leads", "", (200, json!([ada]))),
        (
            "PATCH",
            "/leads/1",
            r#"{"stage":"won"}"#,
            (200, won.clone()),
        ),
        ("GET", "/leads/1", "", (200, won)),
        ("PUT", "/leads/1", r#"{"name":"Bob"}"#, (200, bob.clone())),
        ("DELETE", "/leads/1", "", (200, bob)),
        ("GET", "/leads", "", (200, json!([]))),
        ("POST", "/leads/1/calls", "", (201, json!({"id": 2}))),
    ] {
        assert_eq!(
            told(&system, method, path, body).await,
            answer,
            "{method} {path}"
        );
    }
    for method in ["GET", "PATCH", "PUT", "DELETE"] {
        let (status, _) = told(&system, method, "/leads/1", "").await;
        assert_eq!(status, 404, "{method}");
    }
}

#[tokio::test]
async fn what_it_received_is_told_in_order_and_never_with_the_credential() {
    let (system, control) = running().await;
    assert_eq!(
        ask(&control, "GET", "/ready", "").await,
        (200, "ready".to_owned())
    );
    assert_eq!(ask(&control, "GET", "/received", "").await.1, "[]");
    ask(&system, "POST", "/leads", r#"{"name":"Ada"}"#).await;
    ask(&system, "GET", "/v2/invoices?open=1", "").await;
    assert_eq!(ask(&system, "POST", "/", "not json").await.0, 400);
    let (status, received) = ask(&control, "GET", "/received", "").await;
    assert_eq!(status, 200);
    assert!(!received.contains(CREDENTIAL), "{received}");
    assert_eq!(
        serde_json::from_str::<Value>(&received).unwrap(),
        json!([
            {"method": "POST", "path": "/leads", "body": {"name": "Ada"}},
            {"method": "GET", "path": "/v2/invoices?open=1", "body": null},
            {"method": "POST", "path": "/", "body": "not json"},
        ])
    );
}

#[tokio::test]
async fn what_it_cannot_take_is_refused() {
    let (system, control) = running().await;
    let large = format!(r#"{{"a":"{}"}}"#, "x".repeat(ITEM_MAX_BYTES));
    for (method, path, body, status) in [
        ("POST", "/leads", "[1]", 400),
        ("POST", "/leads", large.as_str(), 413),
        ("OPTIONS", "/leads", "", 405),
    ] {
        assert_eq!(
            ask(&system, method, path, body).await.0,
            status,
            "{method} {path}"
        );
    }
    assert_eq!(ask(&control, "GET", "/leads", "").await.0, 404);
}
