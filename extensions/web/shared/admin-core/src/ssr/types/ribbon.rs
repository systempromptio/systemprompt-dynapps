//! The filter ribbon every filtered list page shares.
//!
//! One pill per dimension holding the choices the filtered set contains, a
//! free-text box, and a chip per active filter with the link that removes it
//! and the link that downloads what it selects. Pages build a [`RibbonView`]
//! from their own facets and hand it to `components/filter-ribbon`; nothing
//! here knows a page's query type.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct RibbonOptionView {
    pub id: String,
    pub label: String,
    pub count: i64,
    pub selected: bool,
}

#[derive(Debug, Serialize)]
pub struct RibbonGroupView {
    pub param: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub options: Vec<RibbonOptionView>,
    pub multi: bool,
    pub active_count: usize,
}

#[derive(Debug, Serialize)]
pub struct RibbonChipView {
    pub group_label: &'static str,
    pub label: String,
    pub remove_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_href: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RibbonSearchView {
    pub name: &'static str,
    pub value: String,
    pub placeholder: &'static str,
}

#[derive(Debug, Serialize)]
pub struct RibbonPreservedView {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct RibbonView {
    pub base_url: String,
    pub preserved: Vec<RibbonPreservedView>,
    pub groups: Vec<RibbonGroupView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<RibbonSearchView>,
    pub chips: Vec<RibbonChipView>,
    pub clear_url: String,
}

impl RibbonGroupView {
    pub fn single<'a, I>(
        param: &'static str,
        label: &'static str,
        icon: &'static str,
        selected: Option<&str>,
        items: I,
    ) -> Self
    where
        I: IntoIterator<Item = (&'a str, String, i64)>,
    {
        let options: Vec<RibbonOptionView> = items
            .into_iter()
            .map(|(id, label, count)| RibbonOptionView {
                selected: selected == Some(id),
                id: id.to_owned(),
                label,
                count,
            })
            .collect();
        Self {
            param,
            label,
            icon,
            active_count: usize::from(selected.is_some_and(|s| !s.is_empty())),
            options,
            multi: false,
        }
    }

    pub fn fixed(
        param: &'static str,
        label: &'static str,
        icon: &'static str,
        selected: Option<&str>,
        items: &[(&str, &str)],
    ) -> Self {
        Self::single(
            param,
            label,
            icon,
            selected,
            items.iter().map(|(v, l)| (*v, (*l).to_owned(), 0)),
        )
    }
}

impl RibbonView {
    pub fn new(base_url: impl Into<String>, clear_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            preserved: Vec::new(),
            groups: Vec::new(),
            search: None,
            chips: Vec::new(),
            clear_url: clear_url.into(),
        }
    }

    pub fn preserve(mut self, pairs: &[(String, String)]) -> Self {
        self.preserved = pairs
            .iter()
            .map(|(name, value)| RibbonPreservedView {
                name: name.clone(),
                value: value.clone(),
            })
            .collect();
        self
    }

    pub fn group(mut self, group: RibbonGroupView) -> Self {
        self.groups.push(group);
        self
    }

    pub fn search(
        mut self,
        name: &'static str,
        value: Option<&str>,
        placeholder: &'static str,
    ) -> Self {
        self.search = Some(RibbonSearchView {
            name,
            value: value.unwrap_or_default().to_owned(),
            placeholder,
        });
        self
    }

    pub fn chip(
        mut self,
        group_label: &'static str,
        label: impl Into<String>,
        remove_url: String,
        export_href: Option<String>,
    ) -> Self {
        self.chips.push(RibbonChipView {
            group_label,
            label: label.into(),
            remove_url,
            export_href,
        });
        self
    }
}
