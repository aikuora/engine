//! A component's bytes in the internal API, as its two kinds of builds send and read them: a
//! version's, and the one an engine's scripts run on.

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use protocol::COMPONENT_MEDIA_TYPE;
use utoipa::IntoResponses;

use super::{error, internal};

/// A component a request brought whole.
pub struct SentComponent(pub Bytes);

/// How a request that brings no component whole is answered.
#[derive(IntoResponses)]
#[expect(
    dead_code,
    reason = "it only declares the answers, which the extractor builds"
)]
pub enum NoComponentSent {
    /// The component's bytes could not be read whole, as when the connection dropped while they were sent; nothing is kept.
    #[response(status = 400)]
    Cut(protocol::Error),
    /// The component is larger than 64 MiB.
    #[response(status = 413)]
    TooLarge(protocol::Error),
    /// The body is not `application/wasm`.
    #[response(status = 415)]
    OtherMedia(protocol::Error),
}

impl<S: Send + Sync> FromRequest<S> for SentComponent {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        let media = request.headers().get(header::CONTENT_TYPE);
        if media.map(HeaderValue::as_bytes) != Some(COMPONENT_MEDIA_TYPE.as_bytes()) {
            return Err(error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "a component is application/wasm",
            ));
        }
        match Bytes::from_request(request, state).await {
            Ok(component) => Ok(Self(component)),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "the component is larger than 64 MiB",
            )),
            Err(_) => Err(error(
                StatusCode::BAD_REQUEST,
                "the component could not be read whole",
            )),
        }
    }
}

/// Answers the component `read`, or `none` when none is kept.
pub fn component_answer<E>(read: Result<Option<Vec<u8>>, E>, none: &str) -> Response {
    match read {
        Ok(Some(component)) => {
            ([(header::CONTENT_TYPE, COMPONENT_MEDIA_TYPE)], component).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, none),
        Err(_) => internal(),
    }
}
