//! Inbound notices: one gate that lets an external system put a notice in a
//! person's inbox here, and a declaration that says which systems may and
//! what each may say.
//!
//! The platform already records notices of its own — a document shared, a
//! comment that mentions you — and already carries them to a number in a
//! sidebar, a mark where the thing lives and a notification of the system.
//! What it had no way to take was a notice from somewhere else: a task that
//! finished on a machine that is not this one, a ticket that landed, a
//! pipeline that stopped. This is that way in, and it is deliberately not one
//! integration: the system, its proof, the kinds of notice it may send and
//! what each one carries are [configuration](config), so the second system
//! costs a file and no code.
//!
//! One route — `POST /api/hooks/{source}`, optionally naming the channel —
//! and one order of steps, in [`gate`]. A source proves it is itself by a
//! signature over the body or by a secret it was given ([`auth`]); its body is
//! cut down to the fields its channel declares and nothing else
//! ([`gate::project`]); the person it names is looked up by e-mail
//! ([`recipient`]); and the key it declares is claimed in the same
//! transaction as the notice ([`store`]), so a sender that delivers at least
//! once cannot deliver twice.
//!
//! What this does not do: it never calls out, never reads a secret's value
//! into an answer, never lets the address bar choose the recipient, and never
//! writes a sentence of its own in anybody's language — the surfaces that
//! draw a notice write their own words from its kind and its subjects.

pub mod auth;
pub mod config;
pub mod error;
pub mod extension;
pub mod gate;
pub mod notice;
pub mod recipient;
pub mod router;
pub mod schema;
pub mod state;
pub mod store;

pub use config::{CONFIG_PREFIX, NoticesConfig};
pub use extension::NoticesExtension;
pub use router::{EXTENSION_BASE_PATH, extension_router};
pub use state::{Clock, NoticesState, SystemClock};

systemprompt::extension::register_extension!(NoticesExtension);
