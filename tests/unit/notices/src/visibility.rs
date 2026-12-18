//! What the declaration opens for the notification fabric: the subject kinds
//! the visibility provider claims come from the file, and from nothing else.

use dynapps_notices::{DeclaredSubjects, NoticesConfig};
use systemprompt::extension::notifications::ResourceVisibility;

use crate::support::{farm, gitlab, odoo};

#[test]
fn the_provider_claims_the_kinds_the_declaration_names() {
    let provider = DeclaredSubjects::new(&farm(), None);

    assert_eq!(provider.kinds(), ["routine", "run"]);
}

#[test]
fn a_second_source_is_covered_by_declaring_it_and_nothing_else() {
    let mut both = farm().sources;
    both.extend(gitlab().sources);
    let config = NoticesConfig {
        events_server: dynapps_notices::DEFAULT_EVENTS_SERVER.to_owned(),
        sources: both,
    };

    let provider = DeclaredSubjects::new(&config, None);

    // The gitlab fixture's pipeline notice is about a `run` too: a kind every
    // source may name, claimed once.
    assert_eq!(provider.kinds(), ["routine", "run"]);
}

#[test]
fn a_declaration_without_notices_claims_nothing() {
    // The product tree declares no source at all, and the odoo fixture only
    // publishes events; either way the fabric is left exactly as it was.
    assert!(
        DeclaredSubjects::new(&NoticesConfig::default(), None)
            .kinds()
            .is_empty()
    );
    assert!(DeclaredSubjects::new(&odoo(), None).kinds().is_empty());
}
