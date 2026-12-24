//! The provider port, as an OIDC provider's: its discovery document, its key set, the
//! authorization endpoint, which signs in with no password the person `login_hint` names or else
//! the default one, and the token endpoint, which answers RS256 ID tokens: to the engine, by its
//! client assertion, one whose `aikuora_project_admin` names the person's projects; to an app, by
//! its secret, one with the person's email and a refresh token when it asked for them.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header::{AUTHORIZATION, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::clients::Credentials;
use crate::people::{Given, Profile, SignIn};
use crate::{Issuer, random, unix_now};

/// RFC 7523's client assertion type, the engine's only client authentication.
const JWT_BEARER: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
/// The digits of a percent-encoded byte.
const HEX: &[u8; 16] = b"0123456789ABCDEF";
/// How long an ID token lasts.
const ID_TOKEN_SECONDS: i64 = 300;
/// The scope that puts the person's email in an app's ID tokens.
const EMAIL: &str = "email";
/// The scope that gives an app a refresh token (OIDC Core, section 11).
const OFFLINE_ACCESS: &str = "offline_access";

/// The routes of the provider port over `issuer`.
pub fn router(issuer: Arc<Issuer>) -> Router {
    Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/keys", get(keys))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .with_state(issuer)
}

async fn discovery(State(issuer): State<Arc<Issuer>>) -> Response {
    let at = &issuer.url;
    Json(json!({
        "issuer": at,
        "authorization_endpoint": format!("{at}/authorize"),
        "token_endpoint": issuer.token_endpoint(),
        "jwks_uri": format!("{at}/keys"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "subject_types_supported": ["public"],
        "scopes_supported": ["openid", EMAIL, OFFLINE_ACCESS],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported":
            ["private_key_jwt", "client_secret_basic", "client_secret_post"],
        "token_endpoint_auth_signing_alg_values_supported": ["EdDSA"],
        "code_challenge_methods_supported": ["S256"],
        "claims_supported": ["iss", "sub", "aud", "azp", "nonce", "auth_time", "iat", "exp",
            "email", "email_verified", "aikuora_project_admin"]
    }))
    .into_response()
}

async fn keys(State(issuer): State<Arc<Issuer>>) -> Response {
    Json(issuer.signing.key_set()).into_response()
}

/// An authorization request (OIDC Core, section 3.1.2.1), with PKCE (RFC 7636).
#[derive(Deserialize)]
struct Asked {
    client_id: Option<String>,
    redirect_uri: Option<String>,
    response_type: Option<String>,
    scope: Option<String>,
    state: Option<String>,
    nonce: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    login_hint: Option<String>,
    prompt: Option<String>,
    max_age: Option<String>,
}

impl Asked {
    /// Whether it asks the person to authenticate again now.
    fn fresh(&self) -> bool {
        let login = self
            .prompt
            .as_deref()
            .is_some_and(|prompt| prompt.split(' ').any(|value| value == "login"));
        login || self.max_age.as_deref() == Some("0")
    }

    /// Whether it asks for `scope`.
    fn asks_for(&self, scope: &str) -> bool {
        self.scope
            .as_deref()
            .is_some_and(|asked| asked.split(' ').any(|value| value == scope))
    }

    /// Its S256 challenge, the only method taken.
    fn challenge(&self) -> Option<&str> {
        let s256 = self.code_challenge_method.as_deref() == Some("S256");
        self.code_challenge
            .as_deref()
            .filter(|challenge| s256 && !challenge.is_empty())
    }
}

/// Where the browser goes back to: the client's redirect address with `pairs` and the request's
/// `state`.
fn back(redirect_uri: &str, state: Option<&str>, pairs: &[(&str, &str)]) -> Response {
    let mut location = redirect_uri.to_owned();
    let mut separator = if redirect_uri.contains('?') { '&' } else { '?' };
    for (name, value) in pairs
        .iter()
        .copied()
        .chain(state.map(|state| ("state", state)))
    {
        location.push(separator);
        location.push_str(name);
        location.push('=');
        location.push_str(&encoded(value));
        separator = '&';
    }
    (StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response()
}

/// `value` percent-encoded but for RFC 3986's unreserved characters.
pub(crate) fn encoded(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            text.push('%');
            text.push(char::from(HEX[usize::from(byte >> 4)]));
            text.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    text
}

/// Signs in the person `login_hint` names, or the default one when there is none, with no password,
/// and sends the browser back to the client with a code; anyone unknown or disabled goes back with
/// `error=access_denied`. An unknown client, a redirect address that is not a URL, or one an app did
/// not register goes nowhere.
async fn authorize(State(issuer): State<Arc<Issuer>>, Query(asked): Query<Asked>) -> Response {
    let client_id = asked.client_id.as_deref().unwrap_or_default();
    let app = client_id != issuer.engine.client_id();
    let Some(redirect_uri) = asked.redirect_uri.as_deref().filter(|uri| is_url(uri)) else {
        return (StatusCode::BAD_REQUEST, "no redirect address").into_response();
    };
    if app && !issuer.clients.registered(client_id, redirect_uri) {
        let refused = "an unknown client, or a redirect address it did not register";
        return (StatusCode::BAD_REQUEST, refused).into_response();
    }
    let state = asked.state.as_deref();
    let refused = |error| back(redirect_uri, state, &[("error", error)]);
    if asked.response_type.as_deref() != Some("code") {
        return refused("unsupported_response_type");
    }
    let Some(challenge) = asked.challenge() else {
        return refused("invalid_request");
    };
    let now = unix_now();
    let subject = asked.login_hint.as_ref().or(issuer.default_person.as_ref());
    let subject = subject.map_or("", String::as_str);
    let Some(auth_time) = issuer.people.sign_in(subject, asked.fresh(), now) else {
        return refused("access_denied");
    };
    let Ok(code) = random() else {
        return refused("server_error");
    };
    let given = Given {
        sign_in: SignIn {
            client_id: client_id.to_owned(),
            subject: subject.to_owned(),
            auth_time,
            email: app && asked.asks_for(EMAIL),
        },
        redirect_uri: redirect_uri.to_owned(),
        challenge: challenge.to_owned(),
        nonce: asked.nonce.clone(),
        offline: app && asked.asks_for(OFFLINE_ACCESS),
    };
    issuer.people.give(&code, given, now);
    back(redirect_uri, state, &[("code", &code)])
}

/// Whether `uri` is an http or https URL with a host.
pub(crate) fn is_url(uri: &str) -> bool {
    let rest = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

/// A token request: a code's trade (RFC 6749, section 4.1.3) or a refresh (section 6), with the
/// client's authentication when it is in the form.
#[derive(Deserialize)]
struct Trade {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    client_assertion_type: Option<String>,
    client_assertion: Option<String>,
}

/// An ID token's claims.
#[derive(Serialize)]
struct IdClaims<'a> {
    iss: &'a str,
    sub: &'a str,
    aud: &'a str,
    azp: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<&'a str>,
    auth_time: i64,
    iat: i64,
    exp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    email_verified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aikuora_project_admin: Option<&'a [String]>,
}

/// An OAuth error answer (RFC 6749, section 5.2).
fn oauth_error(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error": error}))).into_response()
}

/// The client a token request authenticates as, by one method alone: the engine by its assertion,
/// an app by its secret; `None` when it does not.
fn authenticated(issuer: &Issuer, headers: &HeaderMap, asked: &Trade, now: i64) -> Option<String> {
    let secret = asked.client_secret.is_some() || headers.contains_key(AUTHORIZATION);
    let asserted = asked.client_assertion.is_some() || asked.client_assertion_type.is_some();
    match (secret, asserted) {
        (false, _) => asserted_engine(issuer, asked, now),
        (true, false) => app_with_secret(issuer, headers, asked),
        (true, true) => None,
    }
}

/// The client id of the app whose secret the request holds, in HTTP Basic or in the form, not both.
fn app_with_secret(issuer: &Issuer, headers: &HeaderMap, asked: &Trade) -> Option<String> {
    let presented = match (headers.get(AUTHORIZATION), &asked.client_secret) {
        (Some(basic), None) => Credentials::from_basic(basic.to_str().ok()?)?,
        (None, Some(secret)) => Credentials {
            client_id: asked.client_id.clone()?,
            secret: secret.clone(),
        },
        _ => return None,
    };
    let named = names(asked, &presented.client_id);
    (named && issuer.clients.authenticate(&presented)).then_some(presented.client_id)
}

/// Whether the form names `client_id` or no client.
fn names(asked: &Trade, client_id: &str) -> bool {
    asked.client_id.as_deref().is_none_or(|id| id == client_id)
}

/// The engine's client id, when the form holds its assertion.
fn asserted_engine(issuer: &Issuer, asked: &Trade, now: i64) -> Option<String> {
    let engine = issuer.engine.client_id();
    let typed = asked.client_assertion_type.as_deref() == Some(JWT_BEARER);
    let assertion = asked.client_assertion.as_deref().unwrap_or_default();
    let taken = names(asked, engine) && typed && issuer.engine.take(assertion, now).is_ok();
    taken.then(|| engine.to_owned())
}

/// Trades a code, once, for the client it was given to with its redirect address and its verifier,
/// or renews an app's ID token with its refresh token, while the person is still signed in.
async fn token(
    State(issuer): State<Arc<Issuer>>,
    headers: HeaderMap,
    Form(asked): Form<Trade>,
) -> Response {
    let now = unix_now();
    let grant = asked.grant_type.as_deref();
    let refreshing = grant == Some("refresh_token");
    if !refreshing && grant != Some("authorization_code") {
        return oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type");
    }
    let Some(client_id) = authenticated(&issuer, &headers, &asked, now) else {
        return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client");
    };
    let signed_in = if refreshing {
        let token = asked.refresh_token.as_deref().unwrap_or_default();
        // A renewed ID token has no nonce, and the refresh token stays the same.
        let renewed = issuer.people.renewed(token, &client_id);
        renewed.map(|sign_in| (sign_in, None, false))
    } else {
        let bound = (
            client_id.as_str(),
            asked.redirect_uri.as_deref().unwrap_or_default(),
            asked.code_verifier.as_deref().unwrap_or_default(),
        );
        let code = asked.code.as_deref().unwrap_or_default();
        let given = issuer.people.trade(code, bound, now);
        given.map(|given| (given.sign_in, given.nonce, given.offline))
    };
    let Some((sign_in, nonce, offline)) = signed_in else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
    };
    let Some(profile) = issuer.people.profile(&sign_in.subject) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
    };
    let claims = id_claims(&issuer, (&sign_in, nonce.as_deref()), &profile, now);
    let (Ok(id_token), Ok(access), Ok(refresh)) =
        (issuer.signing.sign(&claims), random(), random())
    else {
        return oauth_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error");
    };
    let mut answer = json!({
        "access_token": access, "token_type": "Bearer", "expires_in": ID_TOKEN_SECONDS,
        "id_token": id_token
    });
    if offline {
        issuer.people.renew_with(&refresh, sign_in);
        answer["refresh_token"] = refresh.into();
    }
    Json(answer).into_response()
}

/// The claims of an ID token of `sign_in` at `now`: the person's projects only for the engine, and
/// their email only for an app that asked for it, taken as verified since whoever set it said so.
fn id_claims<'a>(
    issuer: &'a Issuer,
    (sign_in, nonce): (&'a SignIn, Option<&'a str>),
    profile: &'a Profile,
    now: i64,
) -> IdClaims<'a> {
    let email = profile.email.as_deref().filter(|_| sign_in.email);
    let engine = sign_in.client_id == issuer.engine.client_id();
    IdClaims {
        iss: &issuer.url,
        sub: &sign_in.subject,
        aud: &sign_in.client_id,
        azp: &sign_in.client_id,
        nonce,
        auth_time: sign_in.auth_time,
        iat: now,
        exp: now + ID_TOKEN_SECONDS,
        email,
        email_verified: email.map(|_| true),
        aikuora_project_admin: engine.then_some(profile.projects.as_slice()),
    }
}
