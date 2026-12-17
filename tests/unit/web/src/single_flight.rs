//! `SingleFlight` lets concurrent callers with one key share one load and
//! keeps nothing once the load has answered; `AuthzCaches::epoch` moves on
//! every invalidation, so the authz hook never joins a load from before one.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use systemprompt_web_admin_core::authz::AuthzCaches;
use systemprompt_web_admin_core::single_flight::SingleFlight;

async fn counted_load(loads: &AtomicUsize, value: u32) -> u32 {
    loads.fetch_add(1, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(50)).await;
    value
}

#[tokio::test]
async fn concurrent_callers_with_one_key_share_one_load() {
    let flight: SingleFlight<&str, u32> = SingleFlight::new();
    let loads = AtomicUsize::new(0);

    let (a, b, c, d) = tokio::join!(
        flight.run("subject", || counted_load(&loads, 7)),
        flight.run("subject", || counted_load(&loads, 8)),
        flight.run("subject", || counted_load(&loads, 9)),
        flight.run("subject", || counted_load(&loads, 10)),
    );

    assert_eq!(
        (a, b, c, d),
        (7, 7, 7, 7),
        "every caller gets the first load's answer"
    );
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    assert_eq!(
        flight.in_flight(),
        0,
        "nothing is kept once the load answered"
    );
}

#[tokio::test]
async fn a_finished_load_is_not_a_cache_and_keys_load_apart() {
    let flight: SingleFlight<&str, u32> = SingleFlight::new();
    let loads = AtomicUsize::new(0);

    let first = flight.run("subject", || counted_load(&loads, 1)).await;
    let second = flight.run("subject", || counted_load(&loads, 2)).await;
    let (left, right) = tokio::join!(
        flight.run("left", || counted_load(&loads, 3)),
        flight.run("right", || counted_load(&loads, 4)),
    );

    assert_eq!((first, second), (1, 2), "the next call loads again");
    assert_eq!((left, right), (3, 4));
    assert_eq!(loads.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn a_cancelled_loader_hands_the_load_to_a_waiting_caller() {
    let flight = Arc::new(SingleFlight::<&str, u32>::new());
    let loads = Arc::new(AtomicUsize::new(0));

    let waiter = {
        let flight = Arc::clone(&flight);
        let loads = Arc::clone(&loads);
        async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            flight.run("subject", || counted_load(&loads, 2)).await
        }
    };
    let cancelled = tokio::time::timeout(
        Duration::from_millis(20),
        flight.run("subject", || counted_load(&loads, 1)),
    );
    let (cancelled, second_answer) = tokio::join!(cancelled, waiter);

    assert!(cancelled.is_err(), "the first caller gave up mid-load");
    assert_eq!(second_answer, 2, "the waiting caller ran the load itself");
    assert_eq!(flight.in_flight(), 0);
}

#[test]
fn the_epoch_moves_on_every_invalidation() {
    let caches = AuthzCaches::new();
    let before = caches.epoch();

    caches.invalidate_all();

    assert_ne!(caches.epoch(), before);
}
