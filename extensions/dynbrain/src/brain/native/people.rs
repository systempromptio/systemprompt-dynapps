//! The people access can be given to.
//!
//! This instance's own active people, found by the words their name, email or
//! id starts with, as the Drive's sharing dialog finds them. Any signed-in
//! person may ask, as they may in the Drive; it names at most 50 a call.

use super::NativeBrain;
use crate::brain::Reply;
use crate::brain::args::PeopleArgs;
use crate::brain::views::{People, Person};

const DEFAULT_LIMIT: u32 = 20;
const MAX_LIMIT: u32 = 50;

impl NativeBrain {
    pub(super) async fn find_people(&self, args: &PeopleArgs) -> Reply<People> {
        let limit = args.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let people = self
            .repo
            .list_people(args.query.trim(), limit)
            .await?
            .into_iter()
            .map(|user| Person {
                id: user.id.as_str().to_owned(),
                name: user.display_name.or(user.full_name).unwrap_or(user.name),
                email: Some(user.email),
            })
            .collect();
        Ok(People { people })
    }
}
