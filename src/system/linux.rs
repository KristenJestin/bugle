//! Linux: a signal on the D-Bus session bus.
//!
//! zbus writes the messages and reads their headers, and the socket is bugle's own, plain and
//! blocking:
//! - `emit` bounds every wait on it, the connection included, needs no runtime and no thread, and
//!   leaves nothing behind;
//! - the listener reads what other programs send without ever holding a message larger than an event,
//!   and one it cannot read costs that message, not the connection.

use std::io::{self, BufRead, BufReader, ErrorKind, Read};
use std::os::unix::net::UnixStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::net::{
    AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect, send, socket_with,
    sockopt,
};
use zbus::Message;
use zbus::address::{Address, transport::Transport, transport::UnixSocket};
use zbus::zvariant::{Endian, Signature, Value, serialized};

use crate::events::{Heard, Shared};
use crate::{Error, Events, Filter, MAX_DATA};

/// A bus that is well answers within a millisecond or so. This is what a program may lose to one that
/// is not: long enough for a busy machine, too short to be taken for a program that froze.
const EMIT_WITHIN: Duration = Duration::from_millis(250);
/// After a bus did not answer, for how long it is not asked again.
const SILENT_FOR: Duration = Duration::from_secs(5);
/// Listening has a thread of its own, and can be more patient.
const LISTEN_WITHIN: Duration = Duration::from_secs(5);
/// Between two looks for a bus that went away: doubled each time, from the first to the last.
const RETRY_FIRST: Duration = Duration::from_millis(250);
const RETRY_LAST: Duration = Duration::from_secs(30);

/// The most that is kept of a message: an event and its header (three names of 255 bytes at most).
const KEPT: usize = MAX_DATA + 4096;

const BUS: &str = "org.freedesktop.DBus";
const SIGNAL: u8 = 4;
const ERROR: u8 = 3;
const RETURN: u8 = 2;

pub(crate) fn emit(source: &str, name: &str, data: &str) -> Result<(), Error> {
    static SILENT_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    let silent = || SILENT_SINCE.lock().unwrap_or_else(PoisonError::into_inner);

    if silent().is_some_and(|since| since.elapsed() < SILENT_FOR) {
        return Err(Error::TimedOut);
    }
    let result = announce(source, name, data);
    if matches!(result, Err(Error::TimedOut)) {
        *silent() = Some(Instant::now());
    }
    result
}

fn announce(source: &str, name: &str, data: &str) -> Result<(), Error> {
    let signal = Message::signal(path_of(source), source, name)
        .and_then(|signal| signal.build(&data))
        .map_err(refused)?;
    // The bus handles what a program sends in order: once it answers this, it has the signal, and the
    // program can end.
    let after = call("GetId", &())?;
    let mut bus = Bus::open(EMIT_WITHIN)?;
    bus.send(signal.data())?;
    bus.send(after.data())?;
    bus.answered(&after)
}

pub(crate) fn listen(filter: Filter) -> Result<Events, Error> {
    Shared::listen(move |shared| hear(shared, &filter))
}

/// The listener's thread. It ends when nobody reads any more, or if there is no bus to begin with.
fn hear(shared: &Shared, filter: &Filter) {
    let mut wait = RETRY_FIRST;
    let mut started = false;
    loop {
        match subscribe(shared, filter) {
            Ok(Some(mut bus)) => {
                if !started {
                    shared.start(Ok(()));
                    started = true;
                }
                let since = Instant::now();
                while let Ok(packet) = bus.read() {
                    // Nothing here is known to panic. Were it to, on what a program made up, it
                    // must not cost the listener.
                    match catch_unwind(AssertUnwindSafe(|| read_event(&packet, filter))) {
                        Ok(Found::Event(heard)) => shared.push(heard),
                        Ok(Found::Nothing) => {}
                        Ok(Found::Bad) | Err(_) => shared.count_dropped(),
                    }
                }
                if since.elapsed() > RETRY_LAST {
                    wait = RETRY_FIRST;
                }
            }
            Ok(None) => return,
            Err(error) if !started => return shared.start(Err(error)),
            Err(_) => {}
        }
        if !shared.pause(wait) {
            return;
        }
        wait = (wait * 2).min(RETRY_LAST);
    }
}

/// A bus that sends what the filter asks for; `None` if nobody reads any more.
fn subscribe(shared: &Shared, filter: &Filter) -> Result<Option<Bus>, Error> {
    // The names were checked: nothing in them needs quoting.
    let mut rule = String::from("type='signal'");
    if let Some(source) = &filter.source {
        rule += &format!(",interface='{source}',path='{}'", path_of(source));
    }
    if let Some(name) = &filter.name {
        rule += &format!(",member='{name}'");
    }
    let add_match = call("AddMatch", &rule.as_str())?;
    let mut bus = Bus::open(LISTEN_WITHIN)?;
    bus.send(add_match.data())?;
    bus.answered(&add_match)?;
    // From here it sleeps for as long as nothing comes.
    let link = bus.0.get_mut();
    link.deadline = None;
    let socket = link.socket.try_clone().map_err(failed)?;
    let unlink = move || {
        let _ = socket.shutdown(std::net::Shutdown::Both);
    };
    Ok(shared.linked(unlink).then_some(bus))
}

fn path_of(source: &str) -> String {
    format!("/{}", source.replace('.', "/"))
}

fn call<B>(method: &str, body: &B) -> Result<Message, Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    Message::method_call("/org/freedesktop/DBus", method)
        .and_then(|call| call.destination(BUS))
        .and_then(|call| call.interface(BUS))
        .and_then(|call| call.build(body))
        .map_err(refused)
}

fn refused(error: zbus::Error) -> Error {
    Error::Unreachable(error.to_string())
}

fn failed(error: io::Error) -> Error {
    match error.kind() {
        // The second is how a socket says that its timeout is over.
        ErrorKind::TimedOut | ErrorKind::WouldBlock => Error::TimedOut,
        _ => Error::Unreachable(error.to_string()),
    }
}

/// A connection to the session bus.
struct Bus(BufReader<Link>);

impl Bus {
    /// Connects and says hello, all that follows included within `within`.
    fn open(within: Duration) -> Result<Self, Error> {
        let deadline = Instant::now() + within;
        let mut last = Error::Unreachable("no address of a session bus".into());
        for address in addresses()? {
            match Link::open(&address, deadline) {
                Ok(link) => {
                    let mut bus = Self(BufReader::new(link));
                    bus.authenticate().map_err(failed)?;
                    bus.send(call("Hello", &())?.data())?;
                    return Ok(bus);
                }
                Err(error) => last = failed(error),
            }
        }
        Err(last)
    }

    /// The bus knows who we are from the socket itself: nothing to say but that.
    fn authenticate(&mut self) -> io::Result<()> {
        self.0.get_mut().send(b"\0AUTH EXTERNAL\r\n")?;
        self.expect("DATA")?;
        self.0.get_mut().send(b"DATA\r\n")?;
        self.expect("OK")?;
        self.0.get_mut().send(b"BEGIN\r\n")
    }

    fn expect(&mut self, word: &str) -> io::Result<()> {
        let mut line = Vec::new();
        self.0.by_ref().take(256).read_until(b'\n', &mut line)?;
        if line.starts_with(word.as_bytes()) {
            return Ok(());
        }
        let line = String::from_utf8_lossy(&line);
        Err(io::Error::other(format!(
            "the session bus refused: {line:?}"
        )))
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.0.get_mut().send(bytes).map_err(failed)
    }

    fn read(&mut self) -> io::Result<Packet> {
        Packet::read(&mut self.0)
    }

    /// Waits until the bus has done what `call` asks, and all that was sent before it.
    fn answered(&mut self, call: &Message) -> Result<(), Error> {
        let serial = call.primary_header().serial_num().get();
        loop {
            let packet = self.read().map_err(failed)?;
            match packet.header() {
                Some(header) if header.kind == RETURN && header.reply_to == Some(serial) => {
                    return Ok(());
                }
                Some(header) if header.kind == ERROR => {
                    let error = header.error.unwrap_or_default();
                    return Err(Error::Unreachable(format!("the session bus says {error}")));
                }
                _ => {}
            }
        }
    }
}

/// Where the session bus is, as every program of the session is told.
fn addresses() -> Result<Vec<Address>, Error> {
    match std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        Ok(list) => list.split(';').map(str::parse).collect(),
        Err(_) => Address::session().map(|address| vec![address]),
    }
    .map_err(refused)
}

/// The socket, with an end to every wait on it until `deadline` is lifted.
struct Link {
    socket: UnixStream,
    deadline: Option<Instant>,
}

impl Link {
    fn open(address: &Address, deadline: Instant) -> io::Result<Self> {
        let address = match address.transport() {
            Transport::Unix(unix) => match unix.path() {
                UnixSocket::File(path) => SocketAddrUnix::new(path.as_path())?,
                UnixSocket::Abstract(name) => {
                    SocketAddrUnix::new_abstract_name(name.as_encoded_bytes())?
                }
                _ => return Err(ErrorKind::Unsupported.into()),
            },
            _ => return Err(ErrorKind::Unsupported.into()),
        };
        let socket = socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )?;
        // The standard library cannot bound this one, and it waits when a bus that is stuck has its
        // line of waiting programs full.
        sockopt::set_socket_timeout(&socket, sockopt::Timeout::Send, Some(left(deadline)?))?;
        rustix::io::retry_on_intr(|| connect(&socket, &address))?;
        Ok(Self {
            socket: socket.into(),
            deadline: Some(deadline),
        })
    }

    fn send(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let wait = self.deadline.map(left).transpose()?;
            self.socket.set_write_timeout(wait)?;
            // Without NOSIGNAL, a bus that leaves could end a program that did not ask for it.
            let sent =
                rustix::io::retry_on_intr(|| send(&self.socket, bytes, SendFlags::NOSIGNAL))?;
            bytes = &bytes[sent..];
        }
        Ok(())
    }
}

impl Read for Link {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let wait = self.deadline.map(left).transpose()?;
        self.socket.set_read_timeout(wait)?;
        self.socket.read(buffer)
    }
}

fn left(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    Ok(left)
}

/// A message as it came: its first bytes, `KEPT` at most.
struct Packet {
    bytes: Vec<u8>,
    endian: Endian,
    /// Where its body starts, if that was kept.
    body: Option<usize>,
    whole: bool,
}

/// What bugle reads of a message's header.
#[derive(Default)]
struct Header {
    kind: u8,
    path: Option<String>,
    interface: Option<String>,
    member: Option<String>,
    error: Option<String>,
    reply_to: Option<u32>,
    one_string: bool,
}

impl Packet {
    /// An error means that the connection is over: ended, or no longer making sense.
    fn read(from: &mut impl Read) -> io::Result<Self> {
        let mut start = [0; 16];
        from.read_exact(&mut start)?;
        let endian = match start[0] {
            b'l' => Endian::Little,
            b'B' => Endian::Big,
            _ => return Err(ErrorKind::InvalidData.into()),
        };
        let number = |at: usize| {
            let bytes = [start[at], start[at + 1], start[at + 2], start[at + 3]];
            u64::from(match endian {
                Endian::Little => u32::from_le_bytes(bytes),
                Endian::Big => u32::from_be_bytes(bytes),
            })
        };
        let body = 16 + number(12).next_multiple_of(8);
        let rest = body + number(4) - 16;

        let kept = rest.min(KEPT as u64);
        let mut bytes = start.to_vec();
        from.by_ref().take(kept).read_to_end(&mut bytes)?;
        let skipped = io::copy(&mut from.by_ref().take(rest - kept), &mut io::sink())?;
        if (bytes.len() - 16) as u64 + skipped < rest {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(Self {
            body: usize::try_from(body).ok().filter(|&at| at <= bytes.len()),
            bytes,
            endian,
            whole: skipped == 0,
        })
    }

    fn data(&self) -> serialized::Data<'_, '_> {
        let context = serialized::Context::new_dbus(self.endian, 0);
        serialized::Data::new(&self.bytes[..], context)
    }

    fn header(&self) -> Option<Header> {
        type Fields<'a> = Vec<(u8, Value<'a>)>;
        self.body?;
        let data = self.data();
        let ((_, kind, _, _, _, _, fields), _) = data
            .deserialize::<(u8, u8, u8, u8, u32, u32, Fields<'_>)>()
            .ok()?;
        let mut header = Header {
            kind,
            ..Header::default()
        };
        for (code, value) in fields {
            match (code, value) {
                (1, Value::ObjectPath(path)) => header.path = Some(path.to_string()),
                (2, Value::Str(name)) => header.interface = Some(name.to_string()),
                (3, Value::Str(name)) => header.member = Some(name.to_string()),
                (4, Value::Str(name)) => header.error = Some(name.to_string()),
                (5, Value::U32(serial)) => header.reply_to = Some(serial),
                (8, Value::Signature(signature)) => {
                    header.one_string = signature == Signature::Str;
                }
                _ => {}
            }
        }
        Some(header)
    }

    /// The one string of the body.
    fn text(&self) -> Option<String> {
        let body = self.data().slice(self.body?..);
        let (text, _) = body.deserialize::<&str>().ok()?;
        Some(text.to_owned())
    }
}

enum Found {
    Event(Heard),
    /// An event that cannot be given to the reader.
    Bad,
    /// Not an event, or not one the filter asks for.
    Nothing,
}

/// Any program can send anything to this connection, whatever the bus was asked for: all is checked.
fn read_event(packet: &Packet, filter: &Filter) -> Found {
    let Some(header) = packet.header() else {
        return Found::Bad;
    };
    let (Some(path), Some(source), Some(name)) = (header.path, header.interface, header.member)
    else {
        return Found::Nothing;
    };
    let asked = |filter: &Option<String>, name| filter.as_ref().is_none_or(|asked| asked == name);
    if header.kind != SIGNAL
        || !header.one_string
        || path != path_of(&source)
        || source == BUS
        || !asked(&filter.source, &source)
        || !asked(&filter.name, &name)
    {
        return Found::Nothing;
    }
    let text = packet.whole.then(|| packet.text()).flatten();
    match text {
        Some(json)
            if json.len() <= MAX_DATA
                && serde_json::from_str::<serde_json::Value>(&json).is_ok() =>
        {
            Found::Event(Heard { source, name, json })
        }
        _ => Found::Bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Filter = Filter {
        source: None,
        name: None,
    };

    fn signal(path: &str, body: &str) -> Vec<u8> {
        let signal = Message::signal(path, "app.timer", "Finished").unwrap();
        signal.build(&body).unwrap().data().to_vec()
    }

    #[test]
    fn a_huge_message_is_never_held_and_the_next_one_is_read() {
        const HUGE: u32 = 100 * 1024 * 1024;
        // Its header says a body of 100 MiB, which then comes.
        let mut start = signal("/app/timer", "");
        let body = start.len() - 5;
        start.truncate(body);
        start[4..8].copy_from_slice(&HUGE.to_ne_bytes());
        let next = signal("/app/timer", "1");
        let mut bus = start
            .as_slice()
            .chain(io::repeat(b' ').take(HUGE.into()))
            .chain(next.as_slice());

        let huge = Packet::read(&mut bus).unwrap();
        assert!(huge.bytes.len() <= KEPT + 16);
        assert!(matches!(read_event(&huge, &ALL), Found::Bad));
        let next = Packet::read(&mut bus).unwrap();
        assert!(matches!(read_event(&next, &ALL), Found::Event(heard) if heard.json == "1"));
    }

    #[test]
    fn a_message_made_up_byte_by_byte_never_panics() {
        let good = signal("/app/timer", "{\"id\":42}");
        for at in 0..good.len() {
            for byte in 0..=255 {
                let mut bad = good.clone();
                bad[at] = byte;
                if let Ok(packet) = Packet::read(&mut bad.as_slice()) {
                    read_event(&packet, &ALL);
                }
            }
        }
    }

    #[test]
    fn a_signal_of_another_form_is_not_an_event() {
        let elsewhere = signal("/somewhere/else", "1");
        let packet = Packet::read(&mut elsewhere.as_slice()).unwrap();
        assert!(matches!(read_event(&packet, &ALL), Found::Nothing));
    }
}
