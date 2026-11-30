//! What an operation answers. The field names are the ones the `docs_*` tools
//! answer with; what Governance adds (`slug`, `inherit_access`, `level`,
//! `asset_urls`) is a new field, never a renamed one.
//!
//! `asset_urls` maps each `asset://<id>` the Markdown names, and the person
//! may read, to a signed download URL.
//!
//! A person the answer names carries an avatar when one is known and a client
//! may show it ([`super::avatar`]): `avatar` on a person and on a grant, and
//! `author_avatar` and `editor_avatar` on an article's metadata. Without one
//! the field is left out.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use systemprompt::identifiers::UserId;

use super::args::Object;
use crate::access::{AccessEntry, Grant, Level, SubjectKind};
use crate::ids::{ArticleId, SpaceId};
use crate::properties::PropertyDefinition;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VariantInfo {
    pub lang: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpaceSummary {
    pub space: SpaceId,
    pub slug: String,
    pub name: String,
    pub lang: String,
    pub langs: Vec<String>,
    pub article_count: usize,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpaceList {
    pub spaces: Vec<SpaceSummary>,
    pub total: usize,
    pub shown: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChildSummary {
    pub article_id: ArticleId,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArticleView {
    pub found: bool,
    pub article_id: ArticleId,
    pub space: SpaceId,
    pub path: String,
    pub title: String,
    pub description: String,
    pub lang: String,
    pub variant: VariantInfo,
    pub markdown: String,
    pub front_matter: Object,
    pub metadata: Object,
    pub revision: i32,
    pub inherit_access: bool,
    pub can_write: bool,
    pub children: Vec<ChildSummary>,
    pub asset_urls: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedArticle {
    pub article_id: ArticleId,
    pub path: String,
    pub title: String,
    pub lang: String,
    pub parent_id: Option<ArticleId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArticleList {
    pub documents: Vec<ListedArticle>,
    pub total: usize,
    pub shown: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Anchor {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineNode {
    pub id: ArticleId,
    pub title: String,
    pub lang: String,
    pub depth: u32,
    pub parent_id: Option<ArticleId>,
    pub has_children: bool,
    pub child_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outline {
    pub anchor: Anchor,
    pub nodes: Vec<OutlineNode>,
    pub total: usize,
    pub shown: usize,
    pub truncated: bool,
    pub has_more: bool,
    pub offset: usize,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Export {
    pub space: SpaceId,
    pub format: String,
    pub mimetype: &'static str,
    pub markdown: String,
    pub size_bytes: usize,
    pub article_count: usize,
    pub asset_urls: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataItem {
    pub id: ArticleId,
    pub title: String,
    pub description: String,
    pub path: String,
    pub lang: String,
    pub space: SpaceId,
    pub is_synced: bool,
    pub can_write: bool,
    pub inherit_access: bool,
    pub author: Option<UserId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_avatar: Option<String>,
    pub created: DateTime<Utc>,
    pub last_editor: Option<UserId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_avatar: Option<String>,
    pub updated: DateTime<Utc>,
    pub parent_id: Option<ArticleId>,
    pub child_count: usize,
    pub variant_langs: Vec<String>,
    pub revision: i32,
    pub front_matter: Object,
    pub metadata: Object,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataList {
    pub documents: Vec<MetadataItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataSchema {
    pub space: SpaceId,
    pub fields: Vec<PropertyDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Created {
    pub article_id: ArticleId,
    pub space: SpaceId,
    pub parent_id: Option<ArticleId>,
    pub title: String,
    pub path: String,
    pub variant: VariantInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreatedNode {
    pub title: String,
    pub article_id: ArticleId,
    pub path: String,
    pub children: Vec<Self>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeCreated {
    pub parent_id: Option<ArticleId>,
    pub nodes: Vec<CreatedNode>,
    pub created: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Updated {
    pub article_id: ArticleId,
    pub title: String,
    #[serde(rename = "updated")]
    pub applied: bool,
    pub revision: i32,
    pub variant: VariantInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Moved {
    pub article_id: ArticleId,
    pub new_parent_id: Option<ArticleId>,
    #[serde(rename = "moved")]
    pub applied: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Trashed {
    pub article_id: ArticleId,
    #[serde(rename = "trashed")]
    pub applied: bool,
}

/// One grant.
///
/// `name` and `email` come only from a proxy instance's source, which names
/// the people it lists; a native grant names its subject by id. `avatar` is
/// the source's for a proxy instance, and the person's own for a native
/// grant to a user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantView {
    pub kind: SubjectKind,
    pub id: String,
    pub level: Level,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

impl From<Grant> for GrantView {
    fn from(grant: Grant) -> Self {
        Self {
            kind: grant.subject.kind,
            id: grant.subject.id,
            level: grant.level,
            name: None,
            email: None,
            avatar: None,
        }
    }
}

impl From<AccessEntry> for GrantView {
    fn from(entry: AccessEntry) -> Self {
        Self {
            kind: entry.subject.kind,
            id: entry.subject.id,
            level: entry.level,
            name: None,
            email: None,
            avatar: None,
        }
    }
}

/// An article's or a space's grants.
///
/// `levels` and `everyone` come only from a proxy instance's source: the
/// levels it can give, fewer than the native four, and the level it gives
/// whoever has no grant of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grants {
    #[serde(rename = "grants")]
    pub own: Vec<GrantView>,
    pub access: Vec<GrantView>,
    pub inherit_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Vec<Level>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub everyone: Option<Level>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct InheritChanged {
    pub article_id: ArticleId,
    pub inherit_access: bool,
}

/// Someone access can be given to.
///
/// A user of this instance, or a person of a proxy instance's source, with the
/// source's id as text, and their avatar when one is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct People {
    pub people: Vec<Person>,
}
