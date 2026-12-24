//! The Rust of the README, word for word: `tests/readme.rs` compares them.

use serde_json::json;

fn announces() {
    bugle::emit("app.timer", "Finished", json!({ "id": 42, "minutes": 25 }));
}

async fn hears() -> Result<(), bugle::Error> {
    let mut events = bugle::listen("app.timer").await?;

    while let Some(event) = events.next().await {
        println!("{} {}: {}", event.source, event.name, event.data);
        // app.timer Finished: {"id":42,"minutes":25}
    }
    Ok(())
}

fn main() -> Result<(), bugle::Error> {
    announces();
    futures_lite::future::block_on(hears())
}
