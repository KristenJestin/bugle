use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use std::time::Duration;

use serde_json::Value;

use crate::Error;

/// How many events wait for a reader that is late. Kept as text (16 KiB at most each), they never
/// take more than 4 MiB.
const WAITING: usize = 256;

/// Something that happened, as a program announced it. Nothing in it is proven: see the
/// [crate's documentation](crate).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Event {
    /// The program that says it speaks: `app.timer`.
    pub source: String,
    /// What happened: `Finished`.
    pub name: String,
    /// What it sent with it.
    pub data: Value,
}

/// The events a listener hears, from [`listen`](crate::listen). Dropping it stops listening.
#[derive(Debug)]
pub struct Events(Arc<Shared>);

impl Events {
    /// The next event. It sleeps until there is one, and goes on through the loss of the system's
    /// channel; `None` would mean that listening is over for good.
    ///
    /// Can be cancelled (`select!`, a timeout) without losing an event.
    pub async fn next(&mut self) -> Option<Event> {
        poll_fn(|context| {
            let mut state = self.0.lock();
            while let Some(heard) = state.queue.pop_front() {
                // Always JSON: checked before it was queued.
                if let Ok(data) = serde_json::from_str(&heard.json) {
                    return Poll::Ready(Some(Event {
                        source: heard.source,
                        name: heard.name,
                        data,
                    }));
                }
            }
            if state.ended {
                return Poll::Ready(None);
            }
            state.waker = Some(context.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// How many events were dropped so far: data over 16 KiB or that is not JSON, or more than 256
    /// events waiting because [`next`](Self::next) was not called fast enough.
    pub fn dropped(&self) -> u64 {
        self.0.lock().dropped
    }

    /// Listening has begun, or it could not.
    pub(crate) async fn started(&self) -> Result<(), Error> {
        poll_fn(|context| {
            let mut state = self.0.lock();
            if let Some(started) = state.started.take() {
                return Poll::Ready(started);
            }
            if state.ended {
                return Poll::Ready(Err(Error::Unreachable("listening stopped".into())));
            }
            state.waker = Some(context.waker().clone());
            Poll::Pending
        })
        .await
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.closed = true;
        let unlink = state.unlink.take();
        drop(state);
        self.0.closed.notify_all();
        if let Some(unlink) = unlink {
            unlink();
        }
    }
}

/// An event as it waits: its data is known to be JSON of a right size.
pub(crate) struct Heard {
    pub(crate) source: String,
    pub(crate) name: String,
    pub(crate) json: String,
}

/// Between the thread that hears and the program that reads.
#[derive(Default)]
pub(crate) struct Shared {
    state: Mutex<State>,
    closed: Condvar,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Heard>,
    dropped: u64,
    waker: Option<Waker>,
    started: Option<Result<(), Error>>,
    /// The reader is gone.
    closed: bool,
    /// The thread is gone.
    ended: bool,
    /// Wakes the thread out of its wait on the system's channel.
    unlink: Option<Box<dyn FnOnce() + Send>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Shared {
    /// Runs `hear` on a thread of its own: it returns when [`linked`](Self::linked) or
    /// [`pause`](Self::pause) says that the reader is gone.
    pub(crate) fn listen(hear: impl FnOnce(&Shared) + Send + 'static) -> Result<Events, Error> {
        /// Says that the thread is gone, however it goes.
        struct End(Arc<Shared>);
        impl Drop for End {
            fn drop(&mut self) {
                self.0.change(|state| state.ended = true);
            }
        }

        let shared = Arc::new(Shared::default());
        let end = End(shared.clone());
        std::thread::Builder::new()
            .name("bugle".into())
            .spawn(move || hear(&end.0))
            .map_err(|error| Error::Unreachable(format!("no thread to listen: {error}")))?;
        Ok(Events(shared))
    }

    pub(crate) fn start(&self, started: Result<(), Error>) {
        self.change(|state| state.started = Some(started));
    }

    pub(crate) fn push(&self, heard: Heard) {
        self.change(|state| {
            if state.queue.len() < WAITING {
                state.queue.push_back(heard);
            } else {
                state.dropped += 1;
            }
        });
    }

    pub(crate) fn count_dropped(&self) {
        self.lock().dropped += 1;
    }

    /// Hands over what ends the wait on the channel. False if the reader is gone already.
    pub(crate) fn linked(&self, unlink: impl FnOnce() + Send + 'static) -> bool {
        let mut state = self.lock();
        state.unlink = Some(Box::new(unlink));
        !state.closed
    }

    /// Waits before the channel is looked for again. False as soon as the reader is gone.
    pub(crate) fn pause(&self, wait: Duration) -> bool {
        let state = self.lock();
        let (state, _) = self
            .closed
            .wait_timeout_while(state, wait, |state| !state.closed)
            .unwrap_or_else(PoisonError::into_inner);
        !state.closed
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        change(&mut state);
        let waker = state.waker.take();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_reader_finds_a_bounded_queue_and_the_count_of_the_rest() {
        let mut events = Events(Arc::default());
        for id in 0..WAITING + 44 {
            events.0.push(Heard {
                source: "app.timer".into(),
                name: "Finished".into(),
                json: id.to_string(),
            });
        }
        assert_eq!(events.dropped(), 44);
        events.0.change(|state| state.ended = true);
        let mut read = 0;
        while let Some(event) = futures_lite::future::block_on(events.next()) {
            assert_eq!(event.data, read);
            read += 1;
        }
        assert_eq!(read, WAITING);
    }
}
