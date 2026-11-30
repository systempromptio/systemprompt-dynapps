//! The avatars a Brain answer may carry.
//!
//! An avatar is a link a client loads to picture a person: the one a proxy
//! instance's source gives (a small inline image), or the one a person set in
//! their settings here. A client loads only an `https:` URL or an inline image
//! (`data:image/…`); anything else (`http:`, `javascript:`, a relative path)
//! is dropped before it leaves the Brain, so a person is shown by their
//! initials instead.

const SHOWN: [&str; 2] = ["https://", "data:image/"];

pub fn shown(avatar: &str) -> bool {
    SHOWN.iter().any(|scheme| {
        avatar
            .get(..scheme.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
    })
}
