//! Where the client's farm-api token comes from: the person looking at the
//! page, per request, never a credential of the console's own.

use std::fmt;
use std::sync::Arc;

use super::viewer::{ViewerRequest, ViewerTokenError, ViewerTokens};

// Why: `Viewer`: not yet bound, `bind` asks the source. `Fixed`: the viewer's
// token, and only `bind` makes one, so no client is built holding a token of
// its own. `Refused`: every call fails with this reason. A client already
// bound is refused rather than rebound, so it never carries one person's
// token to another.
#[derive(Clone)]
pub(super) enum Token {
    Viewer(Arc<dyn ViewerTokens>),
    Fixed(String),
    Refused(Arc<ViewerTokenError>),
}

impl Token {
    pub(super) async fn bind(&self, viewer: ViewerRequest<'_>) -> Self {
        match self {
            Self::Viewer(source) => match source.token_for(viewer).await {
                Ok(token) if !token.trim().is_empty() => Self::Fixed(token.trim().to_owned()),
                Ok(_) => Self::Refused(Arc::new(ViewerTokenError::Empty)),
                Err(reason) => Self::Refused(Arc::new(reason)),
            },
            Self::Fixed(_) => Self::Refused(Arc::new(ViewerTokenError::AlreadyBound)),
            Self::Refused(reason) => Self::Refused(Arc::clone(reason)),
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
