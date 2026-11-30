//! An article's access and the people to give it to, at the source.
//!
//! The source's tools are generic: `people` answers `{"people": [{id, name,
//! email}]}`, `access` answers an article's `{inherit, grants: [{kind, id,
//! name, email, level, inherited}], can_manage}`, and `access_set` takes
//! `{grants: [{kind, id, level}], inherit}` for an article and answers like
//! `access`. The article travels under the name the mapping gives
//! `article_id`. What a person is at the source is the source's business: its
//! ids are text here and go back as it wrote them (digits as a number).
//!
//! The answers are the native Brain's: people with text ids, and [`Grants`]
//! (the own grants, the resolved access without `none`, `inherit_access`),
//! with each grant's `name` and `email` as the source gives them and `levels`
//! saying a source has `read`, `write` and `none` only.
//! Someone the source does not let manage the article's access is
//! `forbidden`, as in a native instance, and so is an answer that carries an
//! `error`. Only people hold access at a source: a group or role grant, or
//! `manage`, is refused before anything is sent. Replacing the grants sends
//! `none` for each own grant the new list leaves out, since a source changes
//! only the grants it is sent; `copy_inherited` has no counterpart there.
//! Without a tool for `access` and `access_set` the grants stay
//! `managed_at_source`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
// JSON: the source's answers and the arguments sent to it are the JSON a
// tool call carries.
use serde_json::{Value, json};
use systemprompt::models::execution::context::RequestContext;

use super::ProxyBrain;
use crate::access::{Level, SubjectKind};
use crate::brain::Reply;
use crate::brain::args::{AccessSetArgs, GrantInput};
use crate::brain::fault::{BrainFault, SourceFault};
use crate::brain::operation::Operation;
use crate::brain::views::{GrantView, Grants, People, Person};
use crate::ids::ArticleId;

// JSON: a person as the source names them; `email` may be `false`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourcePerson {
    id: Value,
    name: Value,
    email: Value,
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
    level: Level,
    #[serde(default)]
    inherited: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourceAccess {
    inherit: bool,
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
                    name: text(person.name).unwrap_or_default(),
                    email: text(person.email),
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
            sent["grants"] = self.replacing(context, change.article_id, wanted).await?;
        }
        let answer = self
            .access_call(context, Operation::AccessSet, sent)
            .await?;
        encode(&grants(shape(answer)?)?)
    }

    // JSON: the grants sent: the ones asked for, then `none` for each own
    // grant they leave out.
    async fn replacing(
        &self,
        context: &RequestContext,
        article: ArticleId,
        wanted: &[GrantInput],
    ) -> Reply<Value> {
        if let Some(reason) = wanted.iter().find_map(refusal) {
            return Err(BrainFault::Invalid(reason));
        }
        let current: SourceAccess = shape(
            self.access_call(context, Operation::Access, json!({ "article_id": article }))
                .await?,
        )?;
        let own = current
            .grants
            .iter()
            .filter(|grant| !grant.inherited && grant.level != Level::NoAccess)
            .map(|grant| text_id(&grant.id))
            .collect::<Reply<Vec<String>>>()?;
        let dropped = own
            .into_iter()
            .filter(|id| !wanted.iter().any(|grant| grant.id == *id))
            .map(|id| source_grant(SubjectKind::User, &id, Level::NoAccess));
        Ok(wanted
            .iter()
            .map(|grant| source_grant(grant.kind, &grant.id, grant.level))
            .chain(dropped)
            .collect())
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
    })
}

// JSON: the source's answer read into one of the shapes above; an answer
// that carries an `error` is the source refusing.
fn shape<T: DeserializeOwned>(answer: Value) -> Reply<T> {
    if let Some(error) = answer.get("error").and_then(Value::as_str) {
        return Err(SourceFault::Refused(error.to_owned()).into());
    }
    serde_json::from_value(answer).map_err(|error| {
        SourceFault::Invalid(format!(
            "the source answered in an unexpected shape: {error}"
        ))
        .into()
    })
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

// JSON: one grant as the source takes it.
fn source_grant(kind: SubjectKind, id: &str, level: Level) -> Value {
    json!({ "kind": kind, "id": source_id(id), "level": level })
}

// JSON: an id back to the source the way it wrote it.
fn source_id(id: &str) -> Value {
    id.parse::<i64>()
        .map_or_else(|_| json!(id), |number| json!(number))
}
