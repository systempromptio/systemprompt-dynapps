//! Identity domain of the admin dashboard.
//!
//! Who the people on this instance are, how they sign in, and what their
//! groups, projects and roles grant.
//!
//! - [`repositories`] — users and their sessions, devices, federated
//!   identities, roles and settings; groups and projects with their members and
//!   AD mappings; the people-usage rollups; developer login codes; the password
//!   credentials of the email and password sign-in; and the `groups` sync plane
//!   with the `groups.yaml` declaration it projects.
//! - [`routes`] — the route fragments the admin composition root merges: the
//!   users, groups, projects, roles and access-control pages and API, the
//!   profile page, the password accounts page, and the Entra ID, developer and
//!   email and password sign-in routes.
//! - [`sso`] — the Entra ID OIDC provider of core's SSO driver and the event
//!   sink that records their sign-ins.
//! - [`password_login_config`] — the `password-login.yaml` switch of the email
//!   and password sign-in, off unless the file turns it on.
//! - [`password_secret`] — generating, hashing (argon2id) and checking a
//!   password.
//! - [`authz`] — the group, project and role subject-attribute providers.
//! - [`services`] — the bridge profile the profile page renders, and creating,
//!   resetting and closing password accounts.
//! - [`sign_out`] — ending the browser session a sign-out request carries.
//! - [`notifications`] — the `group:<id>` notification audience resolver.
//!
//! The three providers, the SSO provider and their event sink, the
//! `groups` sync plane and the users, groups and
//! projects export datasets register with core through `inventory`, so a
//! binary that serves authorization, sync or exports must link this crate.

pub mod authz;
mod export;
pub(crate) mod handlers;
pub mod notifications;
pub mod password_login_config;
pub mod password_secret;
pub mod repositories;
pub mod routes;
pub mod services;
pub mod sign_out;
pub mod sso;

pub use handlers::dev_login::{
    DEV_LOGIN_PATH, dev_login_allowed, dev_login_enabled, dev_login_url,
};
pub use handlers::password_accounts::PASSWORD_ACCOUNTS_PATH;
pub use handlers::password_login::{PASSWORD_LOGIN_PATH, sanitize_login_redirect};
pub use handlers::sso_alias::SsoDeps;
