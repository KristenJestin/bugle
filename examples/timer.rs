//! A program that announces, whole: `timer start 42 tea`, `timer finish 42 25`, `timer clear`, and
//! `timer events --json` for what it announces.

use bugle::{Declared, Description, Program};
use serde_json::json;

const TIMER: Program = Program::new(
    "app.timer",
    "Timer",
    &[
        Description {
            name: "Started",
            when: "A timer was started",
            data: &[("id", "the timer's number"), ("label?", "what it is for")],
            example: || json!({ "id": 42, "label": "tea" }),
        },
        Description {
            name: "Finished",
            when: "A timer reached its end",
            data: &[("id", "the timer's number"), ("minutes", "how long it ran")],
            example: || json!({ "id": 42, "minutes": 25 }),
        },
        Description {
            name: "Cleared",
            when: "Every timer was removed",
            data: &[],
            example: || json!({}),
        },
    ],
);
const STARTED: Declared = TIMER.event("Started");
const FINISHED: Declared = TIMER.event("Finished");
const CLEARED: Declared = TIMER.event("Cleared");

fn main() -> Result<(), std::num::ParseIntError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let error = match args.as_slice() {
        ["start", id, label @ ..] => {
            let id: u32 = id.parse()?;
            bugle::emit(STARTED, json!({ "id": id, "label": label.first() }))
        }
        ["finish", id, minutes] => {
            let (id, minutes): (u32, u32) = (id.parse()?, minutes.parse()?);
            bugle::emit(FINISHED, json!({ "id": id, "minutes": minutes }))
        }
        ["clear"] => bugle::emit(CLEARED, json!({})),
        ["events", "--json"] => {
            println!("{}", TIMER.describe());
            None
        }
        _ => {
            eprintln!(
                "usage: timer start <id> [label] | finish <id> <minutes> | clear | events --json"
            );
            std::process::exit(2);
        }
    };
    if let Some(error) = error {
        eprintln!("not announced: {error}");
    }
    Ok(())
}
