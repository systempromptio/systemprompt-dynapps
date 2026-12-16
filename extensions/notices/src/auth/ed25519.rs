//! A signature over `<timestamp>.<raw body>` with a key only the sender
//! holds.
//!
//! The bytes signed are the ones that arrived, not a re-serialisation of
//! them: a body read into JSON and written back is a different string, and
//! its signature would never verify. The timestamp is signed with the body so
//! a recording of a request cannot be replayed later, and a request whose
//! timestamp is outside the window is refused whatever its signature says.
//!
//! A sender rotates by publishing a second key: the gate accepts any declared
//! key, so the old and the new overlap for as long as the deploy takes. The
//! key id a sender sends alongside is not read — with a handful of keys,
//! trying them is cheaper than trusting the sender's label for which to try.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};

const KEY_BYTES: usize = 32;

#[must_use]
pub fn raw_key(declared: &str) -> Option<Vec<u8>> {
    let bytes = URL_SAFE_NO_PAD
        .decode(declared.trim_end_matches('='))
        .or_else(|_| STANDARD.decode(declared))
        .ok()?;
    (bytes.len() == KEY_BYTES).then_some(bytes)
}

#[must_use]
pub fn verified(keys: &[Vec<u8>], timestamp: &str, body: &[u8], signature: &str) -> bool {
    let Ok(signature) = STANDARD
        .decode(signature)
        .or_else(|_| URL_SAFE_NO_PAD.decode(signature.trim_end_matches('=')))
    else {
        return false;
    };
    let mut signed = Vec::with_capacity(timestamp.len() + 1 + body.len());
    signed.extend_from_slice(timestamp.as_bytes());
    signed.push(b'.');
    signed.extend_from_slice(body);
    keys.iter().any(|key| {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(&signed, &signature)
            .is_ok()
    })
}

#[must_use]
pub fn fresh(timestamp: &str, now_secs: i64, max_age_secs: u32) -> bool {
    timestamp
        .parse::<i64>()
        .is_ok_and(|sent| now_secs.abs_diff(sent) <= u64::from(max_age_secs))
}
