//! The provider port, in plain HTTP, where `egress` reaches the external system of every connector
//! at the same address. It takes a request's method, path and body, and never its headers.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Json, Response};
use serde_json::{Map, Value, json};

use crate::Shared;
use crate::store::{ITEM_MAX_BYTES, Received, Refused, Store};

/// The routes of the provider port over `shared`: any path; a body over the limit is `413`.
pub fn router(shared: Shared) -> Router {
    Router::new()
        .fallback(answer)
        .layer(DefaultBodyLimit::max(ITEM_MAX_BYTES))
        .with_state(shared)
}

/// Keeps the request as received, then answers it from what the system holds.
async fn answer(
    State(shared): State<Shared>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Result<Response, Refused> {
    let mut store = shared.store();
    store.receive(Received {
        method: method.to_string(),
        path: uri
            .path_and_query()
            .map_or_else(|| uri.path().to_owned(), ToString::to_string),
        body: as_received(&body),
    });
    answered(&mut store, &method, uri.path(), &body)
}

/// The body as JSON, or as text when it is not JSON; `null` for none.
fn as_received(body: &Bytes) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
}

fn answered(
    store: &mut Store,
    method: &Method,
    path: &str,
    body: &Bytes,
) -> Result<Response, Refused> {
    let value = match *method {
        Method::GET => store.held(path),
        Method::DELETE => store.remove(path),
        Method::POST => {
            let added = store.add(path, fields(body)?)?;
            return Ok((StatusCode::CREATED, Json(added)).into_response());
        }
        Method::PUT => fields(body).and_then(|fields| store.replace(path, fields)),
        Method::PATCH => fields(body).and_then(|fields| store.change(path, fields)),
        _ => Err(Refused::Method),
    };
    value.map(|value| Json(value).into_response())
}

/// The fields of a body, none for an empty one, as a call without any is sent.
fn fields(body: &Bytes) -> Result<Map<String, Value>, Refused> {
    if body.is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_slice(body).map_err(|_| Refused::NotAnObject)
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let (status, why) = match self {
            Self::NoItem => (StatusCode::NOT_FOUND, "no such item"),
            Self::NotAnObject => (StatusCode::BAD_REQUEST, "the body is not a JSON object"),
            Self::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "the item is too large"),
            Self::Method => (
                StatusCode::METHOD_NOT_ALLOWED,
                "only GET, POST, PUT, PATCH and DELETE",
            ),
        };
        (status, Json(json!({ "error": why }))).into_response()
    }
}
