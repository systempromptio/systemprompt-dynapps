//! A source over its per-minute ceiling is held back until the next minute.

use dynapps_notices::gate::Ceiling;

#[test]
fn a_source_is_held_back_within_the_minute_and_let_go_after() {
    let ceiling = Ceiling::default();
    let start = 1_800_000_000_i64 - 1_800_000_000 % 60;
    assert!(ceiling.admits("farm", start, 2));
    assert!(ceiling.admits("farm", start + 10, 2));
    assert!(!ceiling.admits("farm", start + 59, 2));
    assert!(
        ceiling.admits("gitlab", start + 59, 2),
        "each source has its own"
    );
    assert!(ceiling.admits("farm", start + 60, 2));
}
