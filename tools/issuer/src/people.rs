//! Who the issuer signs in, as the control port sets them, and the codes and refresh tokens it gave:
//! each person by subject, with the projects their role claim names, their email, whether they are
//! disabled, and when they last authenticated; each code once, for 60 seconds, bound to its client,
//! its redirect address, its PKCE challenge and its nonce; each refresh token bound to its client,
//! until its person is disabled.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// How long a code may be traded.
const CODE_SECONDS: i64 = 60;
/// The longest subject it keeps, as OIDC bounds one (Core, section 2).
const SUBJECT_MAX_CHARS: usize = 255;

/// Whether `subject` is one a person may have.
pub fn is_subject(subject: &str) -> bool {
    (1..=SUBJECT_MAX_CHARS).contains(&subject.chars().count())
}

/// What an ID token may say of a person.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    /// The projects their role claim names.
    pub projects: Vec<String>,
    pub email: Option<String>,
}

/// A person the control port set.
#[derive(Debug, Clone, Default)]
struct Person {
    profile: Profile,
    disabled: bool,
    /// When they last authenticated, in seconds since the Unix epoch; `None` before their first.
    authenticated_at: Option<i64>,
}

/// A person's sign-in to a client, which every ID token of it states again.
#[derive(Debug, Clone)]
pub struct SignIn {
    pub client_id: String,
    pub subject: String,
    pub auth_time: i64,
    /// Whether its ID tokens carry the person's email.
    pub email: bool,
}

/// What a code was given for.
#[derive(Debug, Clone)]
pub struct Given {
    pub sign_in: SignIn,
    pub redirect_uri: String,
    /// The S256 challenge of the verifier that trades it.
    pub challenge: String,
    pub nonce: Option<String>,
    /// Whether a refresh token comes with its ID token.
    pub offline: bool,
}

/// A code, and until when it may be traded.
struct Code {
    given: Given,
    expires_at: i64,
}

/// The people, the codes and the refresh tokens, each behind its own lock.
#[derive(Default)]
pub struct People {
    known: Mutex<HashMap<String, Person>>,
    codes: Mutex<HashMap<String, Code>>,
    refreshing: Mutex<HashMap<String, SignIn>>,
}

impl People {
    /// Sets `subject`'s profile and whether they are disabled, keeping when they authenticated.
    /// Disabling them ends their refresh tokens for good.
    pub fn set(&self, subject: &str, profile: Profile, disabled: bool) {
        if let Ok(mut people) = self.known.lock() {
            let person = people.entry(subject.to_owned()).or_default();
            person.profile = profile;
            person.disabled = disabled;
        }
        if disabled && let Ok(mut refreshing) = self.refreshing.lock() {
            refreshing.retain(|_, sign_in| sign_in.subject != subject);
        }
    }

    /// Signs `subject` in at `now`: when they authenticated, again now when `fresh` or the first
    /// time; `None` for someone unknown or disabled.
    pub fn sign_in(&self, subject: &str, fresh: bool, now: i64) -> Option<i64> {
        let mut people = self.known.lock().ok()?;
        let person = people.get_mut(subject).filter(|person| !person.disabled)?;
        let authenticated_at = match person.authenticated_at {
            Some(at) if !fresh => at,
            _ => now,
        };
        person.authenticated_at = Some(authenticated_at);
        Some(authenticated_at)
    }

    /// What an ID token may say of `subject` now; `None` once unknown or disabled.
    pub fn profile(&self, subject: &str) -> Option<Profile> {
        let people = self.known.lock().ok()?;
        let person = people.get(subject).filter(|person| !person.disabled)?;
        Some(person.profile.clone())
    }

    /// Keeps `code` for what it was `given` for, from `now`, dropping the codes already expired.
    pub fn give(&self, code: &str, given: Given, now: i64) {
        if let Ok(mut codes) = self.codes.lock() {
            codes.retain(|_, kept| kept.expires_at > now);
            let expires_at = now + CODE_SECONDS;
            codes.insert(code.to_owned(), Code { given, expires_at });
        }
    }

    /// What `code` was given for, taken once, when it is live at `now`, for `client_id` and
    /// `redirect_uri`, and `verifier` is its challenge's.
    pub fn trade(
        &self,
        code: &str,
        (client_id, redirect_uri, verifier): (&str, &str, &str),
        now: i64,
    ) -> Option<Given> {
        let kept = self.codes.lock().ok()?.remove(code)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let matches = kept.given.sign_in.client_id == client_id
            && kept.given.redirect_uri == redirect_uri
            && kept.given.challenge == challenge;
        (kept.expires_at > now && matches).then_some(kept.given)
    }

    /// Keeps `token` as what renews the ID tokens of `sign_in`.
    pub fn renew_with(&self, token: &str, sign_in: SignIn) {
        if let Ok(mut refreshing) = self.refreshing.lock() {
            refreshing.insert(token.to_owned(), sign_in);
        }
    }

    /// The sign-in the refresh token `token` renews, when it was given to `client_id`.
    pub fn renewed(&self, token: &str, client_id: &str) -> Option<SignIn> {
        let refreshing = self.refreshing.lock().ok()?;
        let sign_in = refreshing.get(token)?;
        (sign_in.client_id == client_id).then(|| sign_in.clone())
    }

    /// Moves `subject`'s last authentication to `at`, for a test that needs it older.
    #[cfg(test)]
    pub fn authenticated(&self, subject: &str, at: i64) {
        if let Ok(mut people) = self.known.lock()
            && let Some(person) = people.get_mut(subject)
        {
            person.authenticated_at = Some(at);
        }
    }
}
