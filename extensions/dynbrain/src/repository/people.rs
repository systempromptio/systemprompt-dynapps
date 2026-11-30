//! The people access can be given to.
//!
//! The active people of core's user directory whose name, email or id starts
//! with the words asked for, as the Drive's sharing dialog finds them. Service
//! accounts are never listed. A person's avatar is the `avatar_url` they set
//! in their settings (`user_settings`, the admin's profile page), as it was
//! written.

use std::collections::HashMap;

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

    pub async fn list_avatars(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, String>, BrainError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = sqlx::query!(
            r#"SELECT user_id, avatar_url AS "avatar_url!"
                 FROM user_settings
                WHERE user_id = ANY($1::text[]) AND avatar_url IS NOT NULL"#,
            ids
        )
        .fetch_all(&*self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.user_id, row.avatar_url))
            .collect())
    }
}
