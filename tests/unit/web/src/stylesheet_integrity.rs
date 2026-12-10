//! Stylesheet integrity gate, ported from the governance redesign's
//! `check-repo-standards.mjs`.
//!
//! The textual standards and the design rules read a stylesheet line by line
//! or declaration by declaration; none of them asks whether a browser can
//! parse it, or whether any page ever loads it. Splitting sheets to hold the
//! line limit once broke both, with every other gate green:
//!
//! - a comment cut in half: its `/*` stayed in one sheet and its `*/` landed
//!   further down or in the next one, and every rule in between, the base
//!   button and the topbar search among them, became comment;
//! - a brace left over or missing: a stray `}` or an `@layer` never closed
//!   swallows the rules after it, in the sheet and in the concatenated
//!   `admin-bundle.css` alike;
//! - a sheet registered in the manifest that no template links: it ships, and
//!   no page ever asks for it.
//!
//! All three are held at zero.

use crate::support::{repo_root, walk};

use std::path::{Path, PathBuf};

use systemprompt::extension::AssetPaths;
use systemprompt::extension::prelude::Extension;
use systemprompt_web_extension::extension::WebExtension;

// Registered and linked by no template in this repository since before the
// redesign; nothing here consumes it.
const NOT_LINKED: &[&str] = &["css/requirements-review.css"];

#[derive(Debug, PartialEq, Eq)]
enum Fault {
    UnclosedComment(usize),
    StrayCommentClose(usize),
    UnclosedBrace(usize),
    StrayBrace(usize),
}

// What a browser would trip on, by line: a comment that never closes, a `*/`
// with no comment open, a `{` never closed and a `}` with nothing to close.
// Braces inside a comment count for nothing.
fn faults(css: &str) -> Vec<Fault> {
    let mut out = Vec::new();
    let mut braces: Vec<usize> = Vec::new();
    let mut comment: Option<usize> = None;
    for (idx, line) in css.lines().enumerate() {
        let line_no = idx + 1;
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let tail = &bytes[i..];
            if comment.is_some() {
                if tail.starts_with(b"*/") {
                    comment = None;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if tail.starts_with(b"/*") {
                comment = Some(line_no);
                i += 2;
                continue;
            }
            if tail.starts_with(b"*/") {
                out.push(Fault::StrayCommentClose(line_no));
                i += 2;
                continue;
            }
            match tail.first() {
                Some(b'{') => braces.push(line_no),
                Some(b'}') if braces.pop().is_none() => {
                    out.push(Fault::StrayBrace(line_no));
                },
                _ => {},
            }
            i += 1;
        }
    }
    if let Some(line_no) = comment {
        out.push(Fault::UnclosedComment(line_no));
    }
    out.extend(braces.into_iter().map(Fault::UnclosedBrace));
    out
}

struct TestPaths {
    storage: PathBuf,
    dist: PathBuf,
}

impl AssetPaths for TestPaths {
    fn storage_files(&self) -> &Path {
        &self.storage
    }
    fn web_dist(&self) -> &Path {
        &self.dist
    }
}

fn templates_text(root: &Path) -> String {
    let mut templates = Vec::new();
    walk(&root.join("storage/files/admin"), "hbs", &mut templates);
    walk(&root.join("services/web/templates"), "html", &mut templates);
    assert!(
        !templates.is_empty(),
        "no admin or site templates under {}",
        root.display()
    );
    templates
        .iter()
        .map(|t| {
            std::fs::read_to_string(t)
                .unwrap_or_else(|e| panic!("read {}: {e}", t.display()))
                .replace("{{CSS_BASE_PATH}}", "/css")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_stylesheet_parses_as_written() {
    let root = repo_root();
    let mut sheets = Vec::new();
    walk(&root.join("storage/files/css"), "css", &mut sheets);
    assert!(!sheets.is_empty(), "no stylesheets under storage/files/css");

    let mut broken = Vec::new();
    for sheet in &sheets {
        let rel = sheet
            .strip_prefix(&root)
            .unwrap_or(sheet)
            .display()
            .to_string();
        if rel.ends_with("css/admin-bundle.css") {
            continue;
        }
        let css = std::fs::read_to_string(sheet)
            .unwrap_or_else(|e| panic!("read {}: {e}", sheet.display()));
        broken.extend(faults(&css).into_iter().map(|f| format!("{rel}: {f:?}")));
    }
    assert!(
        broken.is_empty(),
        "stylesheets a browser cannot parse as written (a split comment or a stray or missing brace swallows every rule after it):\n{}",
        broken.join("\n")
    );
}

#[test]
fn every_registered_stylesheet_is_linked_by_a_template() {
    let root = repo_root();
    let paths = TestPaths {
        storage: root.join("storage/files"),
        dist: root.join("web/dist"),
    };
    let linked = templates_text(&root);
    let unlinked: Vec<String> = WebExtension::new()
        .required_assets(&paths)
        .iter()
        .map(|a| a.destination().to_owned())
        .filter(|d| {
            d.starts_with("css/")
                && Path::new(d)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
        })
        .filter(|d| !NOT_LINKED.contains(&d.as_str()))
        .filter(|d| !linked.contains(&format!("/{d}")))
        .collect();
    assert!(
        unlinked.is_empty(),
        "registered stylesheets no template links (they ship and no page loads them; add the <link>):\n{}",
        unlinked.join("\n")
    );
}

#[test]
fn a_cut_comment_and_a_stray_brace_are_faults() {
    assert!(faults(".a { color: red; }\n/* whole */\n").is_empty());
    assert!(faults("/* { not a brace } */\n.a { }\n").is_empty());
    assert_eq!(
        faults("/* an opener only\n.a { color: red; }\n"),
        [Fault::UnclosedComment(1)]
    );
    assert_eq!(
        faults("   the tail of a cut comment. */\n.a { }\n"),
        [Fault::StrayCommentClose(1)]
    );
    assert_eq!(
        faults("@layer components {\n.a { }\n"),
        [Fault::UnclosedBrace(1)]
    );
    assert_eq!(faults(".a { }\n}\n"), [Fault::StrayBrace(2)]);
}
