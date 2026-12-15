//! The password itself: how one is generated, hashed and checked.
//!
//! A password is hashed with argon2id at its default cost and only the PHC
//! string is ever stored. The check runs the same argon2 work whether or not
//! an account exists: an unknown email is checked against
//! [`DUMMY_PASSWORD_HASH`], a well-formed argon2id hash at the default cost
//! that no password is known to match, so the time an answer takes does not
//! tell which emails have a password. A stored hash that does not parse
//! matches nothing. Both are CPU-bound for tens of milliseconds, so the
//! `_blocking` forms run them off the async runtime, on a blocking thread.
//!
//! A generated password is 20 characters from an alphabet with no character
//! that is easy to misread (`0`/`O`/`o`, `1`/`I`/`l`), drawn from the thread
//! CSPRNG, so an administrator can read it out once to the person it is for.

use argon2::password_hash::Error as Argon2Error;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use rand::Rng;

pub const GENERATED_PASSWORD_LEN: usize = 20;

pub const PASSWORD_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";

#[doc(hidden)]
pub const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$aUDzQ5iNn7v5t9wb5TbhtQ$hKWzdarlVsVf/9/PKpSY3a4jOFw75PPiqQUKzmhEiAA";

#[derive(Debug, thiserror::Error)]
pub enum PasswordHashError {
    #[error("password hashing failed")]
    Argon2(#[source] Argon2Error),
    #[error("password hashing task failed")]
    Blocking(#[from] tokio::task::JoinError),
}

#[must_use]
pub fn generate_password() -> String {
    let mut rng = rand::rng();
    (0..GENERATED_PASSWORD_LEN)
        .map(|_| char::from(PASSWORD_ALPHABET[rng.random_range(0..PASSWORD_ALPHABET.len())]))
        .collect()
}

pub fn hash_password(password: &str) -> Result<String, PasswordHashError> {
    let hash: PasswordHash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(PasswordHashError::Argon2)?;
    Ok(hash.to_string())
}

#[must_use]
pub fn password_matches(password: &str, stored_hash: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), stored_hash)
        .is_ok()
}

pub async fn hash_password_blocking(password: &str) -> Result<String, PasswordHashError> {
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || hash_password(&password)).await?
}

pub async fn password_matches_blocking(
    password: &str,
    stored_hash: String,
) -> Result<bool, PasswordHashError> {
    let password = password.to_owned();
    let matched =
        tokio::task::spawn_blocking(move || password_matches(&password, &stored_hash)).await?;
    Ok(matched)
}
