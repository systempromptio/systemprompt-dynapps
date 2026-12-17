//! The authorization caches one database's enforcement points share.
//!
//! Entity rules, user roles and parent chains are read on every gateway
//! request by the in-process authz hook, the route entitlement guard and the
//! `/govern/authz` webhook; the subject attribute providers cache their own
//! values the same way. All of them sit on one [`Generation`], so
//! [`AuthzCaches::invalidate_all`] after an access-control sync apply or a
//! console rule edit drops every entry on this replica at once.
//!
//! The `*_loads` fields are not caches: they let concurrent misses for one
//! key share one load (the bridge profile probes up to eight models at once
//! for one caller, each needing the same subject). Their keys start with the
//! [`AuthzCaches::epoch`] a load began in, so a caller arriving after an
//! invalidation never joins a load that began before it. `None` is a load
//! that failed, which every caller sharing it treats as unavailable.

use std::sync::Arc;

use systemprompt::governance::authz::{AccessRule, EntityRow, ParentChainIndex, SubjectAttributes};
use systemprompt::identifiers::UserId;

use crate::single_flight::SingleFlight;
use crate::ttl_cache::{AUTHZ_TTL, Generation, TtlCache};

pub type EntityGrant = (Option<EntityRow>, Vec<AccessRule>);

/// A caller's subject attributes and active roles, as one authorization
/// question reads them.
pub type SubjectSnapshot = (SubjectAttributes, Vec<String>);

#[derive(Debug)]
pub struct AuthzCaches {
    generation: Arc<Generation>,
    pub entity_grants: TtlCache<(String, String), EntityGrant>,
    pub user_roles: TtlCache<UserId, Vec<String>>,
    pub parent_chains: TtlCache<(), ParentChainIndex>,
    pub entity_grant_loads: SingleFlight<(u64, String, String), Option<EntityGrant>>,
    pub parent_chain_loads: SingleFlight<u64, Option<ParentChainIndex>>,
    pub subject_loads: SingleFlight<(u64, UserId), Option<SubjectSnapshot>>,
}

impl Default for AuthzCaches {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthzCaches {
    #[must_use]
    pub fn new() -> Self {
        let generation = Arc::new(Generation::default());
        Self {
            entity_grants: TtlCache::new(AUTHZ_TTL, Arc::clone(&generation)),
            user_roles: TtlCache::new(AUTHZ_TTL, Arc::clone(&generation)),
            parent_chains: TtlCache::new(AUTHZ_TTL, Arc::clone(&generation)),
            entity_grant_loads: SingleFlight::new(),
            parent_chain_loads: SingleFlight::new(),
            subject_loads: SingleFlight::new(),
            generation,
        }
    }

    #[must_use]
    pub fn generation(&self) -> Arc<Generation> {
        Arc::clone(&self.generation)
    }

    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.generation.current()
    }

    pub fn invalidate_all(&self) {
        self.generation.bump();
    }
}
