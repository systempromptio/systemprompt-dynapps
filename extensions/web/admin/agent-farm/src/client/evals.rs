//! Reading how an agent is measured (`docs/farm-api.md` §7.6.2): the same
//! access as the agent itself, nothing of its own. Read-only, free.
//!
//! `get_agent_evals` answers the block's state over its default window:
//! enabled or not, every criterion with its margin, the last hard failure if
//! any, and the measurement's own health. One call serves the Agents list
//! column, the agent's own Evals section and the dashboard's "Needs
//! attention".

use super::{FarmApi, FarmApiError, is_agent_slug};
use crate::models_evals::AgentEvals;

impl FarmApi {
    pub async fn get_agent_evals(
        &self,
        tenant: &str,
        slug: &str,
    ) -> Result<AgentEvals, FarmApiError> {
        if !is_agent_slug(slug) {
            return Err(FarmApiError::BadSlug(slug.to_owned()));
        }
        self.get(&format!("/agents/{slug}/evals"), &[("tenant", tenant)])
            .await
    }
}
