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
//! A channel may also, or instead, publish an **event** on the instance's
//! events server ([`publish`], [`toolset`]), and then the same arriving body
//! that puts a notice in an inbox can start a scheduled task of the Agent
//! Farm or of `DynWork`. The two schemas such an event type needs are generated
//! from the channel's own `fields` and `filters` ([`config::payload_schema`],
//! [`config::input_schema`]), so a second event is a file and no code, and a
//! payload cannot drift from the schema that describes it.
//!
//! What a notice is about ([`config::SubjectDecl`]) is a thing of the sender's
//! world, not a record here, so the fabric would withhold every such notice
//! for want of a provider for its kind. [`visibility`] is that provider, and
//! it is the declaration too: it claims the kinds the file names and answers
//! from what the gate wrote — this notice was for this person.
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
pub mod publish;
pub mod recipient;
pub mod router;
pub mod schema;
pub mod state;
pub mod store;
pub mod toolset;
pub mod visibility;

pub use config::{CONFIG_PREFIX, DEFAULT_EVENTS_SERVER, NoticesConfig};
pub use extension::NoticesExtension;
pub use publish::Publisher;
pub use router::{EXTENSION_BASE_PATH, extension_router};
pub use state::{Clock, NoticesState, SystemClock};
pub use toolset::{DeclaredNoticesToolset, TOOLSET_ID};
pub use visibility::DeclaredSubjects;

systemprompt::extension::register_extension!(NoticesExtension);
