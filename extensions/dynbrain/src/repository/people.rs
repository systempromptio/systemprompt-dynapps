//! The people access can be given to.
//!
//! The active people of core's user directory whose name, email or id starts
//! with the words asked for, as the Drive's sharing dialog finds them. Service
//! accounts are never listed.

use systemprompt::users::User;

use super::BrainRepository;
use crate::error::BrainError;

impl BrainRepository {
    pub async fn list_people(&self, query: &str, limit: u32) -> Result<Vec<User>, BrainError> {
        let found = self
            .users
            .search_active_by_prefix(query, i64::from(limit))
            .await
            .map_err(|error| BrainError::Directory(Box::new(error)))?;
        Ok(found
            .into_iter()
            .filter(|user| !user.is_service_account())
            .collect())
    }
}
