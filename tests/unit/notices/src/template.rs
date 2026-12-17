//! Templates fill holes with field values and nothing else.

use dynapps_notices::config::Template;

fn template(text: &str) -> Result<Template, String> {
    Template::try_from(text.to_owned()).map_err(|error| error.to_string())
}

#[test]
fn holes_take_field_values_and_text_stays() {
    let key = template("{task_id}:question:{seq}").unwrap();
    assert_eq!(key.fields().collect::<Vec<_>>(), ["task_id", "seq"]);
    let filled = key.render(&|name: &str| match name {
        "task_id" => Some("AT-1".to_owned()),
        "seq" => Some("2".to_owned()),
        _ => None,
    });
    assert_eq!(filled, "AT-1:question:2");
}

#[test]
fn a_field_the_notice_lacks_leaves_its_hole_empty() {
    let title = template("{name} failed").unwrap();
    assert_eq!(title.render(&|_: &str| None), " failed");
}

#[test]
fn a_value_is_text_even_when_it_looks_like_a_hole() {
    let body = template("{reason}").unwrap();
    assert_eq!(
        body.render(&|_: &str| Some("{owner}".to_owned())),
        "{owner}"
    );
}

#[test]
fn an_unclosed_empty_or_odd_hole_is_refused() {
    assert!(template("{task_id").unwrap_err().contains("never closed"));
    assert!(template("a{}b").unwrap_err().contains("names no field"));
    assert!(
        template("{Task-Id}")
            .unwrap_err()
            .contains("not a field name")
    );
}
