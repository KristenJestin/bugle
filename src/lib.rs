//! Let your programs tell each other that something happened.
//!
//! One program calls [`emit`]; any other program of the same user that called [`listen`] hears it at
//! once. Neither knows the other.
//!
//! ```no_run
//! use bugle::{Declared, Description, Program};
//! use serde_json::json;
//!
//! const TIMER: Program = Program::new(
//!     "app.timer",
//!     "Timer",
//!     &[Description {
//!         name: "Finished",
//!         when: "A timer reached its end",
//!         data: &[("id", "the timer's number"), ("minutes", "how long it ran")],
//!         example: || json!({ "id": 42, "minutes": 25 }),
//!     }],
//! );
//! const FINISHED: Declared = TIMER.event("Finished");
//!
//! bugle::emit(FINISHED, json!({ "id": 42, "minutes": 25 }));
//! ```
//!
//! ```no_run
//! # async fn hear() -> Result<(), bugle::Error> {
//! let mut events = bugle::listen("app.timer").await?;
//! while let Some(event) = events.next().await {
//!     println!("{} {}: {}", event.source, event.name, event.data);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! - **Declared first**: only an event its [`Program`] describes can be announced, and
//!   [`Program::describe`] gives that description to whoever wants to listen.
//! - **Live only**: an event nobody was listening for is gone.
//! - **One user, one computer**: the channel is the one of the user's session. Two users of the same
//!   computer do not hear each other.
//! - **Not to be trusted**: any program of the user can announce under any name, with any data. Take
//!   an event as news, never as an order.
//! - **No async runtime needed**, and any will do: `emit` is an ordinary call, and the futures of the
//!   listening side can be awaited anywhere.
//!
//! # Cargo features
//!
//! bugle runs on no runtime, but zbus, which it uses on Linux, does not compile without one of the two
//! it knows: `async-io` (default) or `tokio`. A program that already has zbus on tokio saves the other
//! with `default-features = false, features = ["tokio"]`. Nothing else changes.
//!
//! # Systems
//!
//! On Linux an event is a signal on the D-Bus session bus. macOS and Windows compile, and answer
//! [`Error::Unsupported`] for now.

mod declared;
mod error;
mod events;
mod names;
mod system;

pub use declared::{Declared, Description, Program};
pub use error::Error;
pub use events::{Event, Events};

/// The most an event carries: 16 KiB, counted on its data once written as JSON.
pub const MAX_DATA: usize = 16 * 1024;

/// What a listener asked to hear.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Filter {
    pub(crate) source: Option<String>,
    pub(crate) name: Option<String>,
}

/// Announces that `event` happened, with its data: any object `serde` can write whose fields are those
/// the event declares, each of the kind its example shows.
///
/// It never panics on what the system does, and it returns in a bounded time: about a millisecond as
/// a rule, a quarter of a second at worst, when the system's channel is there and does not answer. The
/// calls of the five seconds that follow such a silence return at once, unannounced, so that a program
/// that announces often is not slowed down again and again.
///
/// When it returns `None`, the system has the event: the program can end right after. Otherwise it
/// returns what went wrong, which most programs ignore. Nobody listening is not an error.
///
/// ```no_run
/// # use serde_json::json;
/// # fn finished(finished: bugle::Declared) {
/// if let Some(error) = bugle::emit(finished, json!({ "id": 42, "minutes": 25 })) {
///     eprintln!("not announced: {error}");
/// }
/// # }
/// ```
pub fn emit(event: Declared, data: impl serde::Serialize) -> Option<Error> {
    let Declared { source, event } = event;
    let json = event.written(&data, false);
    json.and_then(|json| system::emit(source, event.name, &json))
        .err()
}

/// Hears every event of the program `source`, from now on.
///
/// It fails if the system's channel cannot be reached now (it waits five seconds at most for an
/// answer). Lost later, the channel is looked for again until it is back, by itself: at first after a
/// quarter of a second, then less and less often, down to every thirty seconds.
pub async fn listen(source: &str) -> Result<Events, Error> {
    names::source(source)?;
    hear(Some(source), None).await
}

/// Hears one event of one program: `listen_event("app.timer", "Finished")`. See [`listen`].
pub async fn listen_event(source: &str, name: &str) -> Result<Events, Error> {
    names::source(source)?;
    names::event(name)?;
    hear(Some(source), Some(name)).await
}

/// Hears every event of every program. See [`listen`].
///
/// The system cannot tell bugle's events from its other signals: on Linux this listener is woken by
/// each signal of the session, and a signal that happens to have the form of an event is taken for
/// one. Prefer [`listen`] in a program that must sleep.
pub async fn listen_all() -> Result<Events, Error> {
    hear(None, None).await
}

async fn hear(source: Option<&str>, name: Option<&str>) -> Result<Events, Error> {
    let events = system::listen(Filter {
        source: source.map(Into::into),
        name: name.map(Into::into),
    })?;
    events.started().await?;
    Ok(events)
}
