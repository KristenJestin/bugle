//! Announces one event, and ends: `announce app.timer Finished '{"id":42}'`.

use serde_json::Value;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, name, data] = args.as_slice() else {
        eprintln!("usage: announce <program> <event> <json>");
        std::process::exit(2);
    };
    let data = serde_json::from_str(data).unwrap_or_else(|_| Value::from(data.as_str()));
    if let Some(error) = bugle::emit(source, name, data) {
        eprintln!("not announced: {error}");
    }
}
