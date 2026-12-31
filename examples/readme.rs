//! The Rust of the README, word for word: `tests/readme.rs` compares them.

use bugle::{Declared, Description, Program};
use serde_json::json;

const TIMER: Program = Program::new(
    "app.timer",
    "Timer",
    &[Description {
        name: "Finished",
        when: "A timer reached its end",
        data: &[("id", "the timer's number"), ("minutes", "how long it ran")],
        example: || json!({ "id": 42, "minutes": 25 }),
    }],
)
.more("timer show <id>");

const FINISHED: Declared = TIMER.event("Finished");

fn announces() {
    bugle::emit(FINISHED, json!({ "id": 42, "minutes": 25 }));
}

async fn hears() -> Result<(), bugle::Error> {
    let mut events = bugle::listen("app.timer").await?;

    while let Some(event) = events.next().await {
        println!("{} {}: {}", event.source, event.name, event.data);
        // app.timer Finished: {"id":42,"minutes":25}
    }
    Ok(())
}

fn describes() {
    println!("{:#}", TIMER.describe());
}

#[test]
fn every_example_is_what_its_event_declares() {
    TIMER.check().unwrap();
}

fn main() -> Result<(), bugle::Error> {
    match std::env::args().nth(1).as_deref() {
        Some("events") => describes(),
        Some("listen") => return futures_lite::future::block_on(hears()),
        _ => announces(),
    }
    Ok(())
}
