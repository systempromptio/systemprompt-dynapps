//! A ceiling per source, per minute, held in this process.
//!
//! It bounds the noise one sender can make — a loop in a sender's own
//! automation, or a leaked query key being tried — while the key is rotated.
//! It is not a quota: a replica counts only its own requests, and a sender
//! spread over replicas gets that many ceilings. A tighter bound would have
//! to be a shared counter, and nothing here is worth a round trip per
//! request.

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy)]
struct Window {
    minute: i64,
    count: u32,
}

#[derive(Debug, Default)]
pub struct Ceiling {
    windows: Mutex<HashMap<String, Window>>,
}

impl Ceiling {
    pub fn admits(&self, source: &str, now_secs: i64, max_per_minute: u32) -> bool {
        if max_per_minute == 0 {
            return true;
        }
        let minute = now_secs.div_euclid(60);
        let Ok(mut windows) = self.windows.lock() else {
            tracing::error!("inbound notices ceiling unreadable; the request is admitted");
            return true;
        };
        let window = windows
            .entry(source.to_owned())
            .or_insert(Window { minute, count: 0 });
        if window.minute != minute {
            *window = Window { minute, count: 0 };
        }
        if window.count >= max_per_minute {
            return false;
        }
        window.count = window.count.saturating_add(1);
        true
    }
}
