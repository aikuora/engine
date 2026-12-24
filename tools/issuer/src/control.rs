//! The control port, in plain HTTP, where a test, or whoever runs the platform, says whom the issuer
//! signs in and to which apps: each person by subject, with the projects their role claim names,
//! their email and whether they are disabled; and each app's client by id, with its secret and its
//! redirect addresses.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Issuer;
use crate::clients::Credentials;
use crate::people::{Profile, is_subject};
use crate::provider::is_url;

/// The most projects a claim names here: past the 256 `conductor` reads, so a test can see it
/// refuse a longer list.
const PROJECTS_MAX: usize = 1024;
/// The longest email it keeps: a local part of 64, `@` and a domain of 255 (RFC 5321).
const EMAIL_MAX_CHARS: usize = 320;
/// The longest client id it keeps, as a subject.
const CLIENT_ID_MAX_CHARS: usize = 255;
const SECRET_MAX_CHARS: usize = 255;
const REDIRECT_URIS_MAX: usize = 32;

/// A body the control port takes, once it is within its bounds.
trait Bounded: DeserializeOwned {
    /// What is wrong with it, if anything.
    fn wrong(&self) -> Option<&'static str>;
}

/// The `T` that `body` holds, or what is wrong with it.
fn read<T: Bounded>(body: &[u8]) -> Result<T, String> {
    let set: T = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    match set.wrong() {
        Some(wrong) => Err(wrong.to_owned()),
        None => Ok(set),
    }
}

/// A person, as a test sets them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetPerson {
    projects: Vec<String>,
    email: Option<String>,
    #[serde(default)]
    disabled: bool,
}

impl Bounded for SetPerson {
    fn wrong(&self) -> Option<&'static str> {
        if self.projects.len() > PROJECTS_MAX {
            return Some("at most 1024 projects");
        }
        let bounded = |email: &String| (1..=EMAIL_MAX_CHARS).contains(&email.chars().count());
        let email = self.email.as_ref().is_none_or(bounded);
        (!email).then_some("an email is 1 to 320 characters")
    }
}

/// An app's client, as a test sets it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetClient {
    secret: String,
    redirect_uris: Vec<String>,
}

impl Bounded for SetClient {
    fn wrong(&self) -> Option<&'static str> {
        if !(1..=SECRET_MAX_CHARS).contains(&self.secret.chars().count()) {
            return Some("a secret is 1 to 255 characters");
        }
        // A redirect address has no fragment (RFC 6749, section 3.1.2).
        let uris = &self.redirect_uris;
        let addresses = (1..=REDIRECT_URIS_MAX).contains(&uris.len())
            && uris.iter().all(|uri| is_url(uri) && !uri.contains('#'));
        (!addresses).then_some("1 to 32 redirect addresses, each an http or https URL")
    }
}

/// The routes of the control port over `issuer`.
pub fn router(issuer: Arc<Issuer>) -> Router {
    Router::new()
        .route("/ready", get(|| async { "ready" }))
        .route("/people/{subject}", put(person))
        .route("/clients/{id}", put(client))
        .with_state(issuer)
}

/// `PUT /people/{subject}`: `204` once set, `400` for a subject out of bounds, `422` naming what is
/// wrong with the body.
async fn person(
    State(issuer): State<Arc<Issuer>>,
    Path(subject): Path<String>,
    body: Bytes,
) -> Response {
    if !is_subject(&subject) {
        return (StatusCode::BAD_REQUEST, "a subject is 1 to 255 characters").into_response();
    }
    let set: SetPerson = match read(&body) {
        Ok(set) => set,
        Err(wrong) => return (StatusCode::UNPROCESSABLE_ENTITY, wrong).into_response(),
    };
    let profile = Profile {
        projects: set.projects,
        email: set.email,
    };
    issuer.people.set(&subject, profile, set.disabled);
    StatusCode::NO_CONTENT.into_response()
}

/// `PUT /clients/{id}`: `204` once added or replaced, `400` for an id that is not one, `409` for
/// the engine's own, which no app may take, `422` naming what is wrong with the body.
async fn client(
    State(issuer): State<Arc<Issuer>>,
    Path(client_id): Path<String>,
    body: Bytes,
) -> Response {
    let printable = client_id.chars().all(|one| one.is_ascii_graphic());
    if !printable || !(1..=CLIENT_ID_MAX_CHARS).contains(&client_id.len()) {
        let refused = "a client id is 1 to 255 printable ASCII characters without whitespace";
        return (StatusCode::BAD_REQUEST, refused).into_response();
    }
    if client_id == issuer.engine.client_id() {
        return (StatusCode::CONFLICT, "the engine's own client id").into_response();
    }
    let set: SetClient = match read(&body) {
        Ok(set) => set,
        Err(wrong) => return (StatusCode::UNPROCESSABLE_ENTITY, wrong).into_response(),
    };
    let secret = set.secret;
    let credentials = Credentials { client_id, secret };
    issuer.clients.set(&credentials, set.redirect_uris);
    StatusCode::NO_CONTENT.into_response()
}
