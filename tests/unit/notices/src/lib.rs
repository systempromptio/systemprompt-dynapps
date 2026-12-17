//! Unit tests for `dynapps-notices`, all of them without a database:
//! - the declaration: the farm's and a second source's both load, and each
//!   declaration that cannot work is refused while booting
//! - templates: holes, literal text, and what a name may be
//! - proof: an Ed25519 signature over the arriving bytes, a header secret and a
//!   query key, each refused when wrong, missing or stale
//! - the channel a body is, the fields that enter, and the event recorded

#[cfg(test)]
mod support;

#[cfg(test)]
mod auth;
#[cfg(test)]
mod config;
#[cfg(test)]
mod event;
#[cfg(test)]
mod project;
#[cfg(test)]
mod rate;
#[cfg(test)]
mod select;
#[cfg(test)]
mod template;
