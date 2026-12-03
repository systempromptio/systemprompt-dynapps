//! Where the client's farm-api token comes from: the person looking at the
//! page, per request, never a credential of the console's own.

use std::fmt;
use std::sync::Arc;

use super::viewer::{ViewerRequest, ViewerTokens};

#[derive(Clone)]
pub(super) enum Token {
    /// Not yet bound to anyone: [`Token::bind`] asks the source for the viewer.
    Viewer(Arc<dyn ViewerTokens>),
    /// A token in hand: the viewer's, once bound, or a fixed one given to
    /// [`super::FarmApi::new`].
    Fixed(String),
    /// The source refused the viewer; every call fails with this reason.
    Refused(String),
}

impl Token {
    pub(super) async fn bind(&self, viewer: ViewerRequest<'_>) -> Self {
        match self {
            Self::Viewer(source) => match source.token_for(viewer).await {
                Ok(token) if !token.trim().is_empty() => Self::Fixed(token.trim().to_owned()),
                Ok(_) => Self::Refused("no token was issued".to_owned()),
                Err(reason) => Self::Refused(reason),
            },
            other => other.clone(),
        }
    }
}

impl fmt::Debug for Token {
    // Why: a derived Debug would print the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Viewer(_) => f.write_str("Viewer"),
            Self::Fixed(_) => f.write_str("Fixed"),
            Self::Refused(reason) => f.debug_tuple("Refused").field(reason).finish(),
        }
    }
}
