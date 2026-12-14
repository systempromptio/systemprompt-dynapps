//! Design-rules gate, ported from the governance redesign's
//! `check-design-rules.mjs`.
//!
//! The admin console speaks one design language (redesign v1, the same visual
//! system as the desktop client): every colour, radius, shadow and type value
//! is a token in `storage/files/css/admin/01-tokens-*.css`, the look of a
//! thing lives in its component stylesheet (`00-` to `10-`), and a page
//! stylesheet (`20-`, `3x-`, `7x-`, `8x-`, `90-`) only lays out. Nothing but
//! this gate keeps it that way: a hex in a page sheet is a value a white-label
//! theme cannot reach, and the next page picks a different one.
//!
//! Three rules, all held at zero, with no exemption list:
//!
//! - literal: a colour, radius, shadow or font value written out by hand in any
//!   admin stylesheet other than the token files. A value is judged after its
//!   token references are taken out, so `color-mix(in oklch, var(--sp-accent)
//!   8%, transparent)` and `oklch(from var(--sp-warning) l c h / .25)` are not
//!   literals, while the fallback in `var(--sp-x, #fff)` is. A `font-size` in
//!   `px`, `rem`, `pt` or `ch` is a literal; one in `em` or `%` is a relation
//!   to the parent and is not.
//! - visual-literal: a page stylesheet deciding how something looks (colour,
//!   border, type, opacity…) with a fixed value. With a token it is allowed.
//! - collision: one `.sp-x` or `.sp-x__y` block defined as a standalone
//!   selector in two zones (all system sheets are one zone, each page is its
//!   own). That is how the overview's `.sp-live` pill once inherited the Drive
//!   live page's `min-block-size: 60vh`.

use crate::support::{repo_root, walk};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const NAMED_COLOURS: &[&str] = &[
    "white",
    "black",
    "red",
    "green",
    "blue",
    "yellow",
    "orange",
    "purple",
    "gray",
    "grey",
    "silver",
    "navy",
    "teal",
    "aqua",
    "lime",
    "maroon",
    "olive",
    "fuchsia",
    "pink",
    "brown",
    "cyan",
    "magenta",
    "gold",
    "beige",
    "ivory",
    "khaki",
    "violet",
    "indigo",
    "salmon",
    "coral",
    "crimson",
    "tomato",
    "azure",
    "plum",
    "orchid",
    "tan",
    "wheat",
    "lavender",
    "turquoise",
    "darkred",
    "darkblue",
    "darkgreen",
    "lightgray",
    "lightgrey",
];

// Values that decide nothing, and so are never a literal.
const NEUTRAL: &[&str] = &[
    "inherit",
    "initial",
    "unset",
    "revert",
    "revert-layer",
    "none",
    "transparent",
    "currentcolor",
    "auto",
    "normal",
    "0",
];

const COLOUR_FUNCTIONS: &[&str] = &[
    "rgb", "rgba", "hsl", "hsla", "oklch", "oklab", "lab", "lch", "hwb",
];
const LENGTH_UNITS: &[&str] = &[
    "px", "rem", "em", "ch", "ex", "vh", "vw", "vmin", "vmax", "%", "pt",
];
// An absolute type size is a decision about the type scale; `0.8em` is not.
const ABSOLUTE_UNITS: &[&str] = &["px", "rem", "pt", "ch"];

const fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

const fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c == '-'
}

fn is_neutral(value: &str) -> bool {
    let value = value.trim();
    NEUTRAL.iter().any(|n| value.eq_ignore_ascii_case(n))
}

fn has_var(value: &str) -> bool {
    value.contains("var(")
}

#[derive(Debug, PartialEq, Eq)]
struct Decl {
    prop: String,
    value: String,
    line: usize,
}

// Comments become spaces, newlines kept, so line numbers stay true and a `;`
// or `{` inside a comment splits nothing.
fn blank_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        let body = &rest[open..];
        let len = body[2..].find("*/").map_or(body.len(), |end| end + 4);
        out.extend(
            body[..len]
                .chars()
                .map(|c| if c == '\n' { '\n' } else { ' ' }),
        );
        rest = &body[len..];
    }
    out.push_str(rest);
    out
}

// The `prop: value` pairs inside `{ }` blocks. At-rule preludes sit outside the
// braces and are skipped. Custom properties are kept and judged by their name
// without the dashes: `--sp-card-border-radius: 4px` outside the token files is
// a radius literal.
fn declarations(css: &str) -> Vec<Decl> {
    let text = blank_comments(css);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut line = 1usize;
    let mut start_line = 1usize;
    for (i, c) in text.char_indices() {
        match c {
            '\n' => line += 1,
            '{' => {
                depth += 1;
                start = i + 1;
                start_line = line;
            },
            '}' => {
                if depth > 0 {
                    push_decl(&text[start..i], start_line, &mut out);
                }
                depth = depth.saturating_sub(1);
                start = i + 1;
                start_line = line;
            },
            ';' if depth > 0 => {
                push_decl(&text[start..i], start_line, &mut out);
                start = i + 1;
                start_line = line;
            },
            _ => {},
        }
    }
    out
}

fn push_decl(chunk: &str, chunk_line: usize, out: &mut Vec<Decl>) {
    let trimmed = chunk.trim();
    if trimmed.is_empty() || trimmed.starts_with('@') {
        return;
    }
    let Some(colon) = trimmed.find(':').filter(|&at| at > 0) else {
        return;
    };
    let prop = trimmed[..colon].trim().to_ascii_lowercase();
    let value = trimmed[colon + 1..].trim();
    if value.is_empty() || !is_property_name(&prop) {
        return;
    }
    let leading = chunk.len() - chunk.trim_start().len();
    out.push(Decl {
        line: chunk_line + chunk[..leading].matches('\n').count(),
        prop,
        value: value.to_owned(),
    });
}

fn is_property_name(prop: &str) -> bool {
    let name = prop.strip_prefix("--").unwrap_or(prop);
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// ---- token references
// --------------------------------------------------------

// End (exclusive) of a bare `var(--name)` starting at `at`. A reference with a
// fallback is not bare: its fallback is a value written by hand.
fn var_end(s: &str, at: usize) -> Option<usize> {
    let rest = s[at..].strip_prefix("var(")?.trim_start();
    let name = rest.strip_prefix("--")?;
    let len = name
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(name.len());
    if len == 0 {
        return None;
    }
    let after = name[len..].trim_start();
    after.starts_with(')').then(|| s.len() - after.len() + 1)
}

// End of a relative colour `fn(from var(--x) channels)` whose `(` is at `open`.
fn relative_colour_end(s: &str, open: usize) -> Option<usize> {
    let inner = s[open + 1..].trim_start().strip_prefix("from")?;
    if !inner.starts_with(char::is_whitespace) {
        return None;
    }
    let origin = s.len() - inner.trim_start().len();
    let end = var_end(s, origin)?;
    s[end..].find(')').map(|close| end + close + 1)
}

fn replace_spans(value: &str, span_end: impl Fn(&str, usize) -> Option<usize>) -> String {
    let mut out = String::with_capacity(value.len());
    let mut at = 0;
    while let Some(c) = value[at..].chars().next() {
        if let Some(end) = span_end(value, at) {
            out.push(' ');
            at = end;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

// The value with its token references taken out: what is left is what the
// declaration decided by hand.
fn without_tokens(value: &str) -> String {
    let relative_gone = replace_spans(value, |s, at| {
        if !s[at..].starts_with(is_name_char) || s[..at].ends_with(is_name_char) {
            return None;
        }
        let len = s[at..]
            .find(|c: char| !is_name_char(c))
            .unwrap_or(s.len() - at);
        s[at + len..]
            .starts_with('(')
            .then(|| relative_colour_end(s, at + len))
            .flatten()
    });
    replace_spans(&relative_gone, var_end)
}

// ---- detectors
// ---------------------------------------------------------------

fn has_hex(value: &str) -> bool {
    value.match_indices('#').any(|(at, _)| {
        let rest = &value[at + 1..];
        let digits = rest
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(rest.len());
        (3..=8).contains(&digits) && !rest[digits..].starts_with(is_word)
    })
}

fn has_colour_function(value: &str) -> bool {
    COLOUR_FUNCTIONS.iter().any(|name| {
        value.match_indices(name).any(|(at, _)| {
            !value[..at].ends_with(is_word)
                && value[at + name.len()..].trim_start().starts_with('(')
        })
    })
}

fn colour_literal(raw: &str) -> bool {
    let value = without_tokens(raw);
    has_hex(&value)
        || has_colour_function(&value)
        || value
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '/'))
            .any(|word| NAMED_COLOURS.contains(&word.to_ascii_lowercase().as_str()))
}

// A number with one of `units`, starting the value or after a space, comma,
// `(` or `:`, the way the JS gate's regular expression reads it.
fn has_unit_number(value: &str, units: &[&str]) -> bool {
    value.char_indices().any(|(at, _)| {
        let starts = at == 0
            || value[..at].ends_with(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ':'));
        starts && number_then_unit(&value[at..], units)
    })
}

fn number_then_unit(s: &str, units: &[&str]) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let int = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let mut rest = &s[int..];
    let mut digits = int;
    if let Some(frac) = rest.strip_prefix('.') {
        let n = frac
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(frac.len());
        if n > 0 {
            rest = &frac[n..];
            digits = n;
        }
    }
    digits > 0
        && units.iter().any(|unit| {
            rest.strip_prefix(unit)
                .is_some_and(|after| unit.ends_with(is_word) != after.starts_with(is_word))
        })
}

fn is_colour_property(prop: &str) -> bool {
    matches!(
        prop,
        "color"
            | "background"
            | "background-color"
            | "background-image"
            | "border"
            | "outline"
            | "outline-color"
            | "fill"
            | "stroke"
            | "caret-color"
            | "accent-color"
            | "text-decoration-color"
            | "column-rule-color"
            | "scrollbar-color"
    ) || prop
        .strip_prefix("border")
        .and_then(|p| p.strip_suffix("-color"))
        .is_some_and(|middle| {
            let side = middle
                .strip_prefix("-block")
                .or_else(|| middle.strip_prefix("-inline"))
                .unwrap_or(middle);
            matches!(
                side,
                "" | "-start" | "-end" | "-top" | "-right" | "-bottom" | "-left"
            )
        })
}

fn is_radius_property(prop: &str) -> bool {
    prop.match_indices("border").any(|(at, _)| {
        (at == 0 || prop[..at].ends_with('-'))
            && prop[at + "border".len()..]
                .strip_suffix("-radius")
                .is_some_and(|m| {
                    m.is_empty()
                        || (m.starts_with('-')
                            && !m.ends_with('-')
                            && !m.contains("--")
                            && m.chars().all(is_name_char))
                })
    })
}

// The kind of literal this declaration writes by hand, if any.
fn literal_kind(prop: &str, value: &str) -> Option<&'static str> {
    let prop = prop.strip_prefix("--").unwrap_or(prop);
    if is_colour_property(prop) && colour_literal(value) {
        return Some("color");
    }
    if is_radius_property(prop) && has_unit_number(value, LENGTH_UNITS) && !has_var(value) {
        return Some("radius");
    }
    if matches!(prop, "box-shadow" | "text-shadow") && !is_neutral(value) && !has_var(value) {
        return Some("shadow");
    }
    let font = (prop == "font-family" && !has_var(value) && !is_neutral(value))
        || (matches!(prop, "font-size" | "font")
            && has_unit_number(value, ABSOLUTE_UNITS)
            && !has_var(value));
    font.then_some("font")
}

// Properties that decide how a thing looks. A page stylesheet may lay out
// (grid, flex, size, spacing, overflow, order) and nothing else by hand.
fn is_visual_property(prop: &str) -> bool {
    let all = |rest: &str, f: fn(char) -> bool| !rest.is_empty() && rest.chars().all(f);
    matches!(
        prop,
        "color"
            | "background"
            | "background-color"
            | "background-image"
            | "background-clip"
            | "box-shadow"
            | "text-shadow"
            | "border"
            | "outline"
            | "font"
            | "letter-spacing"
            | "text-transform"
            | "text-decoration"
            | "line-height"
            | "opacity"
            | "filter"
            | "backdrop-filter"
            | "fill"
            | "stroke"
            | "mix-blend-mode"
            | "caret-color"
            | "accent-color"
    ) || prop
        .strip_prefix("border-")
        .is_some_and(|r| r.chars().all(is_name_char))
        || prop
            .strip_prefix("outline-")
            .is_some_and(|r| all(r, |c| c.is_ascii_lowercase()))
        || prop
            .strip_prefix("font-")
            .is_some_and(|r| all(r, is_name_char))
        || prop
            .strip_prefix("text-decoration-")
            .is_some_and(|r| all(r, |c| c.is_ascii_lowercase()))
}

// ---- roles and zones
// ---------------------------------------------------------

fn is_token_sheet(name: &str) -> bool {
    name.starts_with("01-tokens-")
}

fn layer(name: &str) -> &str {
    name.split_once('-').map_or("", |(prefix, _)| prefix)
}

fn is_page_sheet(name: &str) -> bool {
    let layer = layer(name);
    layer == "20"
        || layer == "90"
        || (layer.len() == 2
            && layer.starts_with(['3', '7', '8'])
            && layer.ends_with(|c: char| c.is_ascii_digit()))
}

// Every system stylesheet (00-10: shell, kit, components, utilities) is one
// zone, so a component split over `06-table.css` and `06-table2.css` is no
// collision; each page is its own zone, keyed by its page name, so
// `20-page-overview.css` and `20-page-overview-live.css` are the same page.
fn zone_of(name: &str) -> String {
    let stem = name
        .strip_suffix(".css")
        .unwrap_or(name)
        .trim_end_matches(|c: char| c.is_ascii_digit());
    let layer = layer(stem);
    let word_after = |head: &str| {
        stem.strip_prefix(head)
            .map(|rest| {
                rest.chars()
                    .take_while(char::is_ascii_lowercase)
                    .collect::<String>()
            })
            .filter(|word| !word.is_empty())
    };
    let two_digits = layer.len() == 2 && layer.chars().all(|c| c.is_ascii_digit());
    if two_digits && (layer.starts_with('0') || layer == "10") {
        return "system".to_owned();
    }
    if let Some(page) = word_after("20-page-") {
        return format!("page:{page}");
    }
    if two_digits
        && (layer.starts_with('7') || matches!(layer, "80" | "81" | "83"))
        && stem[3..].starts_with("analysis")
    {
        return "page:analysis".to_owned();
    }
    if two_digits
        && (layer.starts_with('3') || layer.starts_with('8') || layer == "90")
        && let Some(page) = word_after(&format!("{layer}-"))
    {
        return format!("page:{page}");
    }
    format!("other:{stem}")
}

fn class_run(s: &str) -> usize {
    s.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .unwrap_or(s.len())
}

// Only pseudo-classes, pseudo-elements and attribute selectors follow.
fn states_only(mut tail: &str) -> bool {
    loop {
        if tail.is_empty() {
            return true;
        }
        if let Some(pseudo) = tail.strip_prefix(':') {
            let pseudo = pseudo.strip_prefix(':').unwrap_or(pseudo);
            let len = pseudo
                .find(|c: char| !is_name_char(c))
                .unwrap_or(pseudo.len());
            if len == 0 {
                return false;
            }
            tail = &pseudo[len..];
            if let Some(after) = tail
                .strip_prefix('(')
                .and_then(|args| args.find(')').map(|close| &args[close + 1..]))
            {
                tail = after;
            }
        } else if let Some(attr) = tail.strip_prefix('[') {
            let Some(close) = attr.find(']') else {
                return false;
            };
            tail = &attr[close + 1..];
        } else {
            return false;
        }
    }
}

// The block a standalone selector defines: `.sp-x` or `.sp-x__y`, with at most
// states on it. `.sp-x .y` or `.sp-x.is-open` refine a block, they do not
// define one.
fn defined_block(selector: &str) -> Option<String> {
    let rest = selector.strip_prefix(".sp-")?;
    let name = class_run(rest);
    if name == 0 {
        return None;
    }
    let mut len = "sp-".len() + name;
    let mut tail = &rest[name..];
    if let Some(element) = tail.strip_prefix("__") {
        let run = class_run(element);
        if run > 0 {
            len += 2 + run;
            tail = &element[run..];
        }
    }
    states_only(tail).then(|| selector[1..=len].to_owned())
}

fn block_definitions(css: &str) -> Vec<(String, usize)> {
    let text = blank_comments(css);
    let mut out = Vec::new();
    let mut prelude = 0;
    let mut line = 1;
    for (i, c) in text.char_indices() {
        match c {
            '\n' => line += 1,
            '{' => {
                let selector = text[prelude..i].trim();
                if !selector.is_empty() && !selector.starts_with('@') {
                    out.extend(
                        selector
                            .split(',')
                            .filter_map(|one| defined_block(one.trim()))
                            .map(|class| (class, line)),
                    );
                }
                prelude = i + 1;
            },
            '}' | ';' => prelude = i + 1,
            _ => {},
        }
    }
    out
}

// ---- gates over the repository
// -----------------------------------------------

struct Sheet {
    name: String,
    rel: String,
    css: String,
}

fn admin_sheets(root: &Path) -> Vec<Sheet> {
    let dir = root.join("storage/files/css/admin");
    let mut files: Vec<PathBuf> = Vec::new();
    walk(&dir, "css", &mut files);
    files.sort();
    let sheets: Vec<Sheet> = files
        .iter()
        .map(|path| Sheet {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            rel: path
                .strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string(),
            css: std::fs::read_to_string(path)
                .unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
        })
        .collect();
    // Why: a moved directory hands the gate an empty or partial corpus to find
    // zero violations in; the counts are far below today's, never near them.
    let tokens = sheets.iter().filter(|s| is_token_sheet(&s.name)).count();
    let pages = sheets.iter().filter(|s| is_page_sheet(&s.name)).count();
    assert!(
        tokens >= 5 && pages >= 50,
        "admin stylesheets look incomplete under {}: {tokens} token sheet(s), {pages} page sheet(s)",
        dir.display()
    );
    sheets
}

#[test]
fn admin_stylesheets_take_every_visual_value_from_a_token() {
    let mut findings = Vec::new();
    for sheet in admin_sheets(&repo_root()) {
        let token = is_token_sheet(&sheet.name);
        let page = !token && is_page_sheet(&sheet.name);
        for decl in declarations(&sheet.css) {
            let literal = if token {
                None
            } else {
                literal_kind(&decl.prop, &decl.value)
            };
            let what = match literal {
                Some(kind) => format!("literal/{kind}"),
                None if page
                    && !decl.prop.starts_with("--")
                    && is_visual_property(&decl.prop)
                    && !has_var(&decl.value)
                    && !is_neutral(&decl.value) =>
                {
                    "visual-literal".to_owned()
                },
                None => continue,
            };
            findings.push(format!(
                "  {}:{}  {what}  {}: {}",
                sheet.rel, decl.line, decl.prop, decl.value
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "a visual value written out by hand. Put the colour, radius, shadow or font in \
         storage/files/css/admin/01-tokens-*.css (or name the token that already holds it), and \
         the look of a thing in its component stylesheet (00- to 10-): a page stylesheet only \
         lays out.\n{}",
        findings.join("\n")
    );
}

#[test]
fn every_component_name_is_defined_in_one_zone() {
    let mut defined: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for sheet in admin_sheets(&repo_root()) {
        let zone = zone_of(&sheet.name);
        for (class, line) in block_definitions(&sheet.css) {
            defined
                .entry(class)
                .or_default()
                .entry(zone.clone())
                .or_default()
                .push(format!("{}:{line}", sheet.rel));
        }
    }
    assert!(
        defined.len() > 100,
        "only {} component block(s) found",
        defined.len()
    );
    let collisions: Vec<String> = defined
        .iter()
        .filter(|(_, zones)| zones.len() > 1)
        .map(|(class, zones)| {
            let at: Vec<String> = zones
                .iter()
                .map(|(zone, at)| format!("    {zone}: {}", at.join(", ")))
                .collect();
            format!("  .{class}\n{}", at.join("\n"))
        })
        .collect();
    assert!(
        collisions.is_empty(),
        "a component name defined in more than one zone: the second definition lands on the \
         first one's markup. Rename the page's block (e.g. .sp-<page>-x) or move the shared \
         rules into the component stylesheet:\n{}",
        collisions.join("\n")
    );
}

// ---- the detectors themselves
// ------------------------------------------------

#[test]
fn a_token_is_not_a_literal_and_a_hand_written_value_is() {
    let cases: &[(&str, &str, Option<&str>)] = &[
        ("color", "#1E8F62", Some("color")),
        ("color", "#e5e5e5e5e", None),
        ("background", "var(--sp-bg-surface)", None),
        ("color", "var(--sp-text, #fff)", Some("color")),
        (
            "border-color",
            "color-mix(in oklch, var(--sp-accent) 8%, transparent)",
            None,
        ),
        (
            "background",
            "oklch(from var(--sp-warning) l c h / .25)",
            None,
        ),
        ("background", "oklch(0.6 0.2 300)", Some("color")),
        ("border", "1px solid white", Some("color")),
        ("border-inline-start-color", "rgb(0 0 0)", Some("color")),
        ("--sp-card-border-radius", "4px", Some("radius")),
        ("border-top-left-radius", "4px", Some("radius")),
        ("border-radius", "var(--sp-radius-md)", None),
        ("box-shadow", "0 1px 2px #0002", Some("shadow")),
        ("box-shadow", "0 0 0 1px inset", Some("shadow")),
        ("box-shadow", "var(--sp-shadow-sm)", None),
        ("box-shadow", "none", None),
        ("font-size", "11px", Some("font")),
        ("font-size", "0.8em", None),
        ("font-family", "Inter, sans-serif", Some("font")),
        ("font-family", "inherit", None),
        ("padding", "12px", None),
    ];
    for &(prop, value, expected) in cases {
        assert_eq!(literal_kind(prop, value), expected, "{prop}: {value}");
    }
}

#[test]
fn a_page_may_lay_out_but_not_decide_the_look() {
    for prop in [
        "line-height",
        "border-block-end",
        "opacity",
        "font-weight",
        "outline-offset",
    ] {
        assert!(is_visual_property(prop), "{prop} decides the look");
    }
    for prop in [
        "padding",
        "grid-template-columns",
        "min-block-size",
        "gap",
        "order",
    ] {
        assert!(!is_visual_property(prop), "{prop} only lays out");
    }
    assert!(is_page_sheet("20-page-users.css"));
    assert!(is_page_sheet("79-analysis-conversations2.css"));
    assert!(is_page_sheet("90-login.css"));
    assert!(!is_page_sheet("06-table.css"));
    assert!(!is_page_sheet("10-print.css"));
}

#[test]
fn declarations_skip_comments_and_keep_their_lines() {
    let css = "/* a; b: #fff { */\n.a {\n  color: var(--x);\n  @media (width < 860px) { padding: 0 }\n}\n@media print {\n  .b { color: #000; }\n}\n";
    let got: Vec<(String, usize)> = declarations(css)
        .into_iter()
        .map(|d| (d.prop, d.line))
        .collect();
    assert_eq!(
        got,
        [("color", 3), ("padding", 4), ("color", 7)].map(|(p, l)| (p.to_owned(), l))
    );
}

#[test]
fn zones_group_a_page_and_blocks_are_standalone_selectors() {
    for (name, zone) in [
        ("06-table2.css", "system"),
        ("10-print.css", "system"),
        ("20-page-overview-live.css", "page:overview"),
        ("31-live-page.css", "page:live"),
        ("79-analysis-conversations3.css", "page:analysis"),
        ("82-tools2.css", "page:tools"),
        ("90-login2.css", "page:login"),
    ] {
        assert_eq!(zone_of(name), zone, "{name}");
    }
    let css = ".sp-live, .sp-live__dot:hover, .sp-live .x, .sp-card[open]::before {}\n\
               .sp-a.is-open, .sp-b_c, .other {}\n";
    let got: Vec<(String, usize)> = block_definitions(css);
    assert_eq!(
        got,
        [("sp-live", 1), ("sp-live__dot", 1), ("sp-card", 1)].map(|(c, l)| (c.to_owned(), l))
    );
}
