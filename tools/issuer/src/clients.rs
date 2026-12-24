//! The apps' clients, as the control port sets them: each by its id, with its secret and the
//! redirect addresses it registered. An app authenticates at the token endpoint with that secret,
//! by HTTP Basic or in the form (RFC 6749, section 2.3.1). The engine is none of them.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::Query;
use axum::http::Uri;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use serde::Deserialize;
use sha2::Sha256;

/// A client id and the secret presented for it.
// It never derives `Debug`, so its secret cannot be printed.
#[derive(Deserialize)]
pub struct Credentials {
    pub client_id: String,
    pub secret: String,
}

impl Credentials {
    /// What `Authorization: Basic` holds: the client id and the secret, each form-encoded, joined
    /// by `:` and written in base64; `None` for anything else.
    pub fn from_basic(header: &str) -> Option<Self> {
        let (scheme, encoded) = header.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let pair = String::from_utf8(STANDARD.decode(encoded.trim()).ok()?).ok()?;
        // Neither is in form-encoded text, and either would end the value in the query below.
        if pair.contains(['&', '#']) {
            return None;
        }
        let (client_id, secret) = pair.split_once(':')?;
        // A query is form-encoded too, so axum decodes both halves as one.
        let query: Uri = format!("/?client_id={client_id}&secret={secret}")
            .parse()
            .ok()?;
        Query::try_from_uri(&query).ok().map(|Query(read)| read)
    }
}

/// An app's client: the tag of its secret, and where it may ask for the browser to be sent back.
struct Client {
    tag: Vec<u8>,
    redirect_uris: Vec<String>,
}

/// The apps' clients by id.
#[derive(Default)]
pub struct Clients(Mutex<HashMap<String, Client>>);

/// The HMAC-SHA256 of `secret` under its client's id: secrets are compared through it because its
/// check takes the same time however much of a wrong one is right. `None` if HMAC refuses the id as
/// a key, which it does for no length.
fn tagged(client_id: &str, secret: &str) -> Option<Hmac<Sha256>> {
    let keyed = Hmac::<Sha256>::new_from_slice(client_id.as_bytes()).ok()?;
    Some(keyed.chain_update(secret.as_bytes()))
}

impl Clients {
    /// Adds the client `credentials` name, or replaces the one of that id.
    pub fn set(&self, credentials: &Credentials, redirect_uris: Vec<String>) {
        let tag = tagged(&credentials.client_id, &credentials.secret);
        if let (Some(tag), Ok(mut clients)) = (tag, self.0.lock()) {
            let tag = tag.finalize().into_bytes().to_vec();
            let client = Client { tag, redirect_uris };
            clients.insert(credentials.client_id.clone(), client);
        }
    }

    /// Whether `client_id` is an app's that registered exactly `redirect_uri`.
    pub fn registered(&self, client_id: &str, redirect_uri: &str) -> bool {
        self.0.lock().is_ok_and(|clients| {
            clients
                .get(client_id)
                .is_some_and(|client| client.redirect_uris.iter().any(|uri| uri == redirect_uri))
        })
    }

    /// Whether `presented` holds an app's client id and its secret.
    pub fn authenticate(&self, presented: &Credentials) -> bool {
        let Ok(clients) = self.0.lock() else {
            return false;
        };
        clients.get(&presented.client_id).is_some_and(|client| {
            tagged(&presented.client_id, &presented.secret)
                .is_some_and(|tag| tag.verify_slice(&client.tag).is_ok())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic(pair: &str) -> String {
        format!("Basic {}", STANDARD.encode(pair))
    }

    #[test]
    fn http_basic_holds_a_form_encoded_id_and_secret() {
        let read = Credentials::from_basic(&basic("my%3Aapp:a+b%26c%2B%C3%A9")).unwrap();
        assert_eq!(
            (read.client_id.as_str(), read.secret.as_str()),
            ("my:app", "a b&c+é")
        );
        for refused in [
            "Bearer bm90ZXM6c2VjcmV0".to_owned(),
            "Basic".to_owned(),
            "Basic ***".to_owned(),
            basic("no-colon"),
            basic("app:cut&secret=other"),
            basic("app:cut#short"),
        ] {
            assert!(Credentials::from_basic(&refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn an_app_authenticates_with_its_whole_secret_alone() {
        let clients = Clients::default();
        let of = |client_id: &str, secret: &str| Credentials {
            client_id: client_id.to_owned(),
            secret: secret.to_owned(),
        };
        clients.set(&of("notes", "a-secret"), Vec::new());
        assert!(clients.authenticate(&of("notes", "a-secret")));
        for (id, secret) in [
            ("notes", "a-secre"),
            ("notes", "a-secret\0"),
            ("notes", ""),
            ("other", "a-secret"),
        ] {
            assert!(
                !clients.authenticate(&of(id, secret)),
                "{id} with {secret:?}"
            );
        }
    }
}
