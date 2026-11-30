//! An article's access and the people to give it to, at the source, and the
//! avatars of the people its metadata names.
//!
//! The source's tools are generic: `people` answers `{"people": [{id, name,
//! email, avatar}]}`, `access` answers an article's `{inherit, everyone,
//! grants: [{kind, id, name, email, avatar, level, inherited}], can_manage}`,
//! and `access_set` takes `{grants: [{kind, id, level}], inherit}` for an
//! article, where a level is `read`, `write`, `none` (denied) or `remove` (the
//! own grant dropped), and answers like `access`. The article travels under the
//! name the mapping gives `article_id`. What a person is at the source is the
//! source's business: its ids are text here, and go back as text.
//!
//! The answers are the native Brain's: people with text ids, and [`Grants`]
//! (the own grants, the resolved access without `none`, `inherit_access`), with
//! each grant's `name`, `email` and `avatar` as the source gives them (an
//! avatar only when a client may show it, [`crate::brain::avatar`]), `levels`
//! saying a source has `read`, `write` and `none` only, and `everyone`, the
//! level the source gives whoever has no grant of their own. Someone the source
//! does not let manage the article's access is `forbidden`, as in a native
//! instance, and so is an answer that carries an `error`. Only people hold
//! access at a source: a group or role grant, or `manage`, is refused before
//! anything is sent. Replacing the grants reads the access first and sends only
//! what changes: the grants asked for that differ from the own ones, and
//! `remove` for each own grant the new list leaves out; nothing changed is no
//! call. `copy_inherited` has no counterpart: a source keeps what an article
//! inherited when it stops inheriting. Without a tool for `access` and
//! `access_set` the grants stay `managed_at_source`.
//!
//! The metadata is the source's answer as it came, but for an
//! `author_avatar` or `editor_avatar` a client may not show, which becomes
//! `false`, the source's own "no avatar".

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
// JSON: the source's answers and the arguments sent to it are the JSON a
// tool call carries.
use serde_json::{Value, json};
use systemprompt::models::execution::context::RequestContext;

use super::ProxyBrain;
use crate::access::{Level, SubjectKind};
use crate::brain::args::{AccessSetArgs, GrantInput};
use crate::brain::fault::{BrainFault, SourceFault};
use crate::brain::operation::Operation;
use crate::brain::views::{GrantView, Grants, People, Person};
use crate::brain::{Reply, avatar};
use crate::ids::ArticleId;

// JSON: a person as the source names them; `email` and `avatar` may be
// `false`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourcePerson {
    id: Value,
    name: Value,
    email: Value,
    avatar: Value,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourcePeople {
    people: Vec<SourcePerson>,
}

// JSON: one grant as the source lists it.
#[derive(Debug, Deserialize)]
struct SourceGrant {
    kind: SubjectKind,
    id: Value,
    #[serde(default)]
    name: Value,
    #[serde(default)]
    email: Value,
    #[serde(default)]
    avatar: Value,
    level: Level,
    #[serde(default)]
    inherited: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourceAccess {
    inherit: bool,
    everyone: Option<Level>,
    grants: Vec<SourceGrant>,
    can_manage: bool,
}

impl ProxyBrain {
    // JSON: the search in, the people out with text ids.
    pub(super) async fn source_people(
        &self,
        context: &RequestContext,
        args: Value,
    ) -> Reply<Value> {
        let found: SourcePeople = shape(self.call(context, Operation::People, args).await?)?;
        let people = found
            .people
            .into_iter()
            .map(|person| {
                Ok(Person {
                    id: text_id(&person.id)?,
                    name: name(person.name),
                    email: text(person.email),
                    avatar: shown(person.avatar),
                })
            })
            .collect::<Reply<Vec<Person>>>()?;
        encode(&People { people })
    }

    // JSON: `{article_id}` in, the article's grants out.
    pub(super) async fn source_access(
        &self,
        context: &RequestContext,
        args: Value,
    ) -> Reply<Value> {
        let access: SourceAccess =
            shape(self.access_call(context, Operation::Access, args).await?)?;
        if !access.can_manage {
            return Err(BrainFault::Forbidden);
        }
        encode(&grants(access)?)
    }

    // JSON: the change in, the article's grants after it out.
    pub(super) async fn source_access_set(
        &self,
        context: &RequestContext,
        args: Value,
    ) -> Reply<Value> {
        let change: AccessSetArgs = serde_json::from_value(args).map_err(BrainFault::Arguments)?;
        let mut sent = json!({ "article_id": change.article_id, "inherit": change.inherit });
        if let Some(wanted) = &change.grants {
            let current = self.current(context, change.article_id, wanted).await?;
            let changed = changes(&current, wanted)?;
            if changed.is_empty() && change.inherit.is_none() {
                return encode(&grants(current)?);
            }
            sent["grants"] = Value::Array(changed);
        }
        let answer = self
            .access_call(context, Operation::AccessSet, sent)
            .await?;
        encode(&grants(shape(answer)?)?)
    }

    // Why: the grants are checked before the source is asked anything, and the
    // current access is what a replacement is measured against.
    async fn current(
        &self,
        context: &RequestContext,
        article: ArticleId,
        wanted: &[GrantInput],
    ) -> Reply<SourceAccess> {
        if let Some(reason) = wanted.iter().find_map(refusal) {
            return Err(BrainFault::Invalid(reason));
        }
        let current: SourceAccess = shape(
            self.access_call(context, Operation::Access, json!({ "article_id": article }))
                .await?,
        )?;
        if !current.can_manage {
            return Err(BrainFault::Forbidden);
        }
        Ok(current)
    }

    // JSON: one call of an access tool, its answer as it came.
    async fn access_call(
        &self,
        context: &RequestContext,
        operation: Operation,
        args: Value,
    ) -> Reply<Value> {
        if !self.config.operations.contains_key(&operation) {
            return Err(BrainFault::ManagedAtSource);
        }
        self.call(context, operation, args).await
    }
}

const REMOVE: &str = "remove";

const SOURCE_LEVELS: [Level; 3] = [Level::Read, Level::Write, Level::NoAccess];

const fn refusal(grant: &GrantInput) -> Option<&'static str> {
    match (grant.kind, grant.level) {
        (SubjectKind::Group | SubjectKind::Role, _) => {
            Some("the source of this instance gives access to people only, not to groups or roles")
        },
        (_, Level::Manage) => {
            Some("the source of this instance has the levels read, write and none")
        },
        _ => None,
    }
}

fn grants(access: SourceAccess) -> Reply<Grants> {
    let listed = access
        .grants
        .into_iter()
        .map(|grant| {
            Ok((
                grant.inherited,
                GrantView {
                    kind: grant.kind,
                    id: text_id(&grant.id)?,
                    level: grant.level,
                    name: text(grant.name),
                    email: text(grant.email),
                    avatar: shown(grant.avatar),
                },
            ))
        })
        .collect::<Reply<Vec<(bool, GrantView)>>>()?;
    let own = listed
        .iter()
        .filter(|(inherited, _)| !inherited)
        .map(|(_, grant)| grant.clone())
        .collect();
    let resolved = listed
        .into_iter()
        .filter(|(_, grant)| grant.level != Level::NoAccess)
        .map(|(_, grant)| grant)
        .collect();
    Ok(Grants {
        own,
        access: resolved,
        inherit_access: Some(access.inherit),
        levels: Some(SOURCE_LEVELS.to_vec()),
        everyone: access.everyone,
    })
}

// JSON: the source's answer read into one of the shapes above; an answer
// that carries an `error` is the source refusing.
fn shape<T: DeserializeOwned>(answer: Value) -> Reply<T> {
    if let Some(error) = answer.get("error").and_then(Value::as_str) {
        return Err(SourceFault::Refused(error.to_owned()).into());
    }
    serde_json::from_value(answer).map_err(|error| SourceFault::Shape(error).into())
}

fn encode<T: Serialize>(reply: &T) -> Reply<Value> {
    serde_json::to_value(reply).map_err(BrainFault::Encode)
}

// JSON: an id of the source, a string or a number, as text.
fn text_id(id: &Value) -> Reply<String> {
    match id {
        Value::String(id) if !id.is_empty() => Ok(id.clone()),
        Value::Number(id) => Ok(id.to_string()),
        _ => Err(SourceFault::Invalid("the source named someone without an id".to_owned()).into()),
    }
}

// JSON: a text field of the source; anything but a non-empty string is none.
fn text(value: Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text),
        _ => None,
    }
}

// JSON: an avatar of the source, when a client may show it.
fn shown(value: Value) -> Option<String> {
    text(value).filter(|url| avatar::shown(url))
}

// JSON: the source's metadata, its authors' and editors' avatars checked.
pub(super) fn with_shown_avatars(mut answer: Value) -> Value {
    let documents = answer
        .get_mut("documents")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    for document in documents {
        for key in ["author_avatar", "editor_avatar"] {
            if let Some(found) = document.get_mut(key)
                && !found.as_str().is_some_and(avatar::shown)
            {
                *found = Value::Bool(false);
            }
        }
    }
    answer
}

// JSON: a person's name as the source gives it; anything but a string is an
// empty name.
fn name(value: Value) -> String {
    match value {
        Value::String(name) => name,
        _ => String::new(),
    }
}

// JSON: what a replacement sends: each grant asked for that the article does
// not already hold as its own, then `remove` for each own grant left out.
fn changes(current: &SourceAccess, wanted: &[GrantInput]) -> Reply<Vec<Value>> {
    let own = current
        .grants
        .iter()
        .filter(|grant| !grant.inherited)
        .map(|grant| Ok((text_id(&grant.id)?, grant.level)))
        .collect::<Reply<Vec<(String, Level)>>>()?;
    let asked = wanted
        .iter()
        .filter(|grant| {
            !own.iter()
                .any(|(id, level)| *id == grant.id && *level == grant.level)
        })
        .map(|grant| json!({ "kind": grant.kind, "id": grant.id, "level": grant.level }));
    let dropped = own
        .iter()
        .filter(|(id, _)| !wanted.iter().any(|grant| grant.id == *id))
        .map(|(id, _)| json!({ "kind": SubjectKind::User, "id": id, "level": REMOVE }));
    Ok(asked.chain(dropped).collect())
}
