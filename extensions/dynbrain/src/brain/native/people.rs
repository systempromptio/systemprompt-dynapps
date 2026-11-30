//! The people access can be given to, and the avatars of the people an answer
//! names.
//!
//! This instance's own active people, found by the words their name, email or
//! id starts with, as the Drive's sharing dialog finds them. Any signed-in
//! person may ask, as they may in the Drive; it names at most 50 a call. A
//! person's avatar is the one they set in their settings, when a client may
//! show it.

use std::collections::HashMap;

use super::NativeBrain;
use crate::brain::args::PeopleArgs;
use crate::brain::views::{People, Person};
use crate::brain::{Reply, avatar};

const DEFAULT_LIMIT: u32 = 20;
const MAX_LIMIT: u32 = 50;

impl NativeBrain {
    pub(super) async fn find_people(&self, args: &PeopleArgs) -> Reply<People> {
        let limit = args.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let users = self.repo.list_people(args.query.trim(), limit).await?;
        let ids: Vec<String> = users
            .iter()
            .map(|user| user.id.as_str().to_owned())
            .collect();
        let mut avatars = self.avatars(&ids).await?;
        let people = users
            .into_iter()
            .map(|user| {
                let avatar = avatars.remove(user.id.as_str());
                Person {
                    id: user.id.as_str().to_owned(),
                    name: user.display_name.or(user.full_name).unwrap_or(user.name),
                    email: Some(user.email),
                    avatar,
                }
            })
            .collect();
        Ok(People { people })
    }

    pub(super) async fn avatars(&self, ids: &[String]) -> Reply<HashMap<String, String>> {
        let mut avatars = self.repo.list_avatars(ids).await?;
        avatars.retain(|_, url| avatar::shown(url));
        Ok(avatars)
    }
}
