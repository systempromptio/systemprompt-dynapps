//! What an operation takes.
//!
//! The field names are the ones of the `docs_*`
//! tools, so the proxy can pass a request through unchanged and the MCP server
//! can deserialize a tool call straight into these types.
//!
//! Every field is optional on the wire; the operation says which it needs. A
//! REST route that names its target in the path overwrites the matching field
//! with it.

use serde::{Deserialize, Serialize};
// JSON: front matter, typed metadata and `where` filters are free JSON objects,
// as in the `docs_*` tools.
use serde_json::{Map, Value};

use crate::access::{Level, SubjectKind};
use crate::ids::{ArticleId, SpaceId};

pub type Object = Map<String, Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    First,
    Last,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchArgs {
    pub query: String,
    pub limit: Option<u32>,
    pub lang: Option<String>,
    pub space: Option<SpaceId>,
    #[serde(rename = "where")]
    pub filter: Option<Object>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnswerArgs {
    pub question: String,
    pub lang: Option<String>,
    pub space: Option<SpaceId>,
    pub max_sources: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GetArgs {
    pub article_id: Option<ArticleId>,
    pub path: Option<String>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ListSpacesArgs {
    pub query: Option<String>,
    pub lang: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ListArgs {
    pub space: SpaceId,
    pub lang: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    #[serde(rename = "where")]
    pub filter: Option<Object>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OutlineArgs {
    pub node: Option<ArticleId>,
    pub space: Option<SpaceId>,
    pub mode: Option<String>,
    pub depth: Option<i32>,
    pub max_nodes: Option<u32>,
    pub max_levels: Option<u32>,
    pub lang: Option<String>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportArgs {
    pub space: SpaceId,
    pub format: Option<String>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetadataArgs {
    pub article_id: Option<ArticleId>,
    pub path: Option<String>,
    pub article_ids: Option<Vec<ArticleId>>,
    pub limit: Option<u32>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetadataSchemaArgs {
    pub article_id: Option<ArticleId>,
    pub path: Option<String>,
    pub space: Option<SpaceId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateArgs {
    pub parent_id: Option<ArticleId>,
    pub space: Option<SpaceId>,
    pub title: String,
    pub markdown: Option<String>,
    pub position: Option<Position>,
    pub front_matter: Option<Object>,
    pub metadata: Option<Object>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewNode {
    pub title: String,
    // Why: the proxy sends a node to the source as it serializes, and
    // `translate` drops only the top-level nulls. A `null` here would reach the
    // source as `front_matter: null`, which its schema refuses (it wants an
    // object). A `null` inside `metadata` is a value on purpose, so it stays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front_matter: Option<Object>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Object>,
    pub children: Vec<Self>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeArgs {
    pub parent_id: Option<ArticleId>,
    pub space: Option<SpaceId>,
    pub nodes: Vec<NewNode>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateArgs {
    pub article_id: ArticleId,
    pub title: Option<String>,
    pub markdown: Option<String>,
    pub front_matter: Option<Object>,
    pub metadata: Option<Object>,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MoveArgs {
    pub article_id: ArticleId,
    pub new_parent_id: Option<ArticleId>,
    pub position: Option<Position>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantTarget {
    Space(SpaceId),
    Article(ArticleId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantInput {
    pub kind: SubjectKind,
    pub id: String,
    pub level: Level,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SetGrantsArgs {
    pub grants: Vec<GrantInput>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub struct InheritArgs {
    pub inherit: bool,
    pub copy_inherited: bool,
}

/// Who may be given access: a name or an email to look for, as the access
/// dialog asks while someone types.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PeopleArgs {
    pub query: String,
    pub limit: Option<u32>,
}

/// The access of one article: its grants and whether it inherits.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessArgs {
    pub article_id: ArticleId,
}

/// A change to the access of one article.
///
/// Its own grants are replaced by `grants` when given, and the inheritance
/// switch set when `inherit` is given. It answers the article's access after
/// the change.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessSetArgs {
    pub article_id: ArticleId,
    pub grants: Option<Vec<GrantInput>>,
    pub inherit: Option<bool>,
    pub copy_inherited: bool,
}
