//! What PostgreSQL says besides the result: RAISE NOTICE, "table does not
//! exist, skipping" and warnings. sqlx only gives them as `tracing` events, so
//! a small subscriber keeps those that arrive while a statement runs.

use std::cell::RefCell;
use std::future::Future;
use std::sync::Once;

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};

const TARGET: &str = "sqlx::postgres::notice";
/// A loop with a RAISE inside may say a lot.
const MOST: usize = 1000;

tokio::task_local! {
    static HEARD: RefCell<Vec<String>>;
}

/// Runs `work` and gives the notices that arrived meanwhile.
pub async fn hearing<T>(work: impl Future<Output = T>) -> (T, Vec<String>) {
    static START: Once = Once::new();
    START.call_once(|| {
        // Fails when the program already has a subscriber: then there are no notices.
        let _ = tracing::subscriber::set_global_default(Listener);
    });
    HEARD
        .scope(RefCell::new(vec![]), async {
            let out = work.await;
            (out, HEARD.with(|h| h.take()))
        })
        .await
}

struct Listener;

impl Subscriber for Listener {
    fn register_callsite(&self, m: &'static Metadata<'static>) -> Interest {
        if self.enabled(m) {
            Interest::always()
        } else {
            Interest::never()
        }
    }
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        m.target() == TARGET
    }
    fn event(&self, event: &Event<'_>) {
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
            fn record_str(&mut self, field: &Field, value: &str) {
                if field.name() == "message" {
                    self.0 = value.to_string();
                }
            }
        }
        if event.metadata().target() != TARGET {
            return;
        }
        let mut m = Message(String::new());
        event.record(&mut m);
        let _ = HEARD.try_with(|h| {
            let mut h = h.borrow_mut();
            if h.len() < MOST {
                h.push(m.0);
            }
        });
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}
