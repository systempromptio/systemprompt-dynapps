//! Who a notice is for, and who it is from.
//!
//! An e-mail address is the one identifier every system in use here agrees
//! on, so that is what a notice names and what this looks up. An address
//! nobody on this instance holds is not an error of the sender: a task can be
//! owned by somebody who has no account here, and no retry would change that.
//! The notice is taken in, counted and logged, and no notification is
//! recorded.

use systemprompt::identifiers::UserId;
use systemprompt::users::UserRepository;

pub async fn by_email(
    users: &UserRepository,
    email: &str,
) -> Result<Option<UserId>, systemprompt::users::UserError> {
    Ok(users.find_by_email(email).await?.map(|user| user.id))
}
