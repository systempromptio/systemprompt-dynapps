//! Who a user is for authorization purposes.
//!
//! The identity envelope (roles, directory groups, status), the group
//! memberships it resolves to, the access profile the entitlement matrix
//! resolves against, the scoped listing every person picker reads, and
//! whether a login session is still live.

pub mod group_membership;
pub mod identity;
pub mod listing;
pub mod role;
pub mod session;
