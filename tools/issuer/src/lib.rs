//! The test issuer: an OIDC provider standing in, in a local run and the tests, for the team issuer
//! a team project's admins sign in at, and for the provider its apps sign their end users in at. It
//! signs in, with no password, the person a sign-in's `login_hint` names, or else its default
//! person, as its control port sets them. The engine authenticates only with a client assertion
//! signed by its own key, whose public half the issuer is given, and its ID tokens carry the role
//! claim `aikuora_project_admin`, the projects that person governs. An app authenticates only with
//! the secret its control port sets, and its ID tokens carry the person's email when it asks.

mod assertion;
mod clients;
mod control;
mod people;
mod provider;
mod signing;

use std::io::{self, Read as _};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use tokio::net::TcpListener;

pub use assertion::EngineKeyError;
pub use signing::SigningError;

use assertion::Engine;
use clients::Clients;
use people::{People, Profile, is_subject};
use signing::Signing;

/// What the issuer is started with.
pub struct Settings {
    /// Its issuer, an http or https origin with no path, which its ID tokens name.
    pub issuer: String,
    /// The engine's client id here.
    pub client_id: String,
    /// The engine's public key, as `tools/keys` writes it.
    pub engine_key: String,
    /// The subject of the person signed in when a request names no one, if any.
    pub default_person: Option<String>,
}

/// Why the issuer cannot start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the issuer must be an http or https origin with no path, as `http://localhost:4100`")]
    Issuer,
    #[error("the engine's client id must not be empty")]
    ClientId,
    #[error("the engine's public key file holds {0}")]
    EngineKey(#[from] EngineKeyError),
    #[error("the default person must be a subject of 1 to 255 characters")]
    DefaultPerson,
    #[error(transparent)]
    Signing(#[from] SigningError),
}

/// The issuer: who it is, the engine and the apps it knows, its signing key and its people.
pub struct Issuer {
    /// Its issuer, which its ID tokens name.
    url: String,
    engine: Engine,
    signing: Signing,
    people: People,
    clients: Clients,
    default_person: Option<String>,
}

impl Issuer {
    /// The issuer `settings` describe, with a signing key of its own made now. Its default person
    /// signs in from the start, governing no project and with no email until they are set.
    ///
    /// # Errors
    ///
    /// When a setting is not one, or no key can be made.
    pub fn new(settings: &Settings) -> Result<Self, StartError> {
        if !is_origin(&settings.issuer) {
            return Err(StartError::Issuer);
        }
        if settings.client_id.is_empty() {
            return Err(StartError::ClientId);
        }
        let people = People::default();
        if let Some(subject) = &settings.default_person {
            if !is_subject(subject) {
                return Err(StartError::DefaultPerson);
            }
            people.set(subject, Profile::default(), false);
        }
        let token_endpoint = format!("{}/token", settings.issuer);
        Ok(Self {
            engine: Engine::read(&settings.engine_key, &settings.client_id, &token_endpoint)?,
            url: settings.issuer.clone(),
            signing: Signing::new()?,
            people,
            clients: Clients::default(),
            default_person: settings.default_person.clone(),
        })
    }

    /// Its token endpoint, which the engine's assertions name as their audience.
    fn token_endpoint(&self) -> String {
        format!("{}/token", self.url)
    }
}

/// Whether `issuer` is an http or https origin: a scheme and a host, with no path, query or fragment.
fn is_origin(issuer: &str) -> bool {
    let host = issuer
        .strip_prefix("https://")
        .or_else(|| issuer.strip_prefix("http://"));
    host.is_some_and(|host| !host.is_empty() && !host.contains(['/', '?', '#', '@']))
}

/// Serves the provider on `provider` and the control port on `control`, until either fails.
///
/// # Errors
///
/// When the control port's listener fails.
pub async fn serve(
    provider: TcpListener,
    control: TcpListener,
    issuer: Arc<Issuer>,
) -> io::Result<()> {
    let providing = provider::router(Arc::clone(&issuer));
    let answering = tokio::spawn(async move { axum::serve(provider, providing).await });
    let served = axum::serve(control, control::router(issuer)).await;
    answering.abort();
    served
}

/// 32 random bytes of the operating system's, in unpadded base64url: a code, an access token or a
/// refresh token.
fn random() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Now, in seconds since the Unix epoch.
fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests;
