//! What issues #1 and #7 ask for, each on a private bus of the test's own. The bus is named to a program by
//! its environment, so what announces and listens is always a child process: the examples, or this
//! very binary running one of its `child_` tests.
#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use bugle::{Declared, Description, Program};
use serde_json::json;

const SOON: Duration = Duration::from_secs(10);
/// Long enough for what must not come.
const A_WHILE: Duration = Duration::from_millis(500);

const TIMER: Program = Program::new(
    "app.timer",
    "Timer",
    &[Description {
        name: "Finished",
        when: "A timer reached its end",
        data: &[("id", "the timer's number"), ("minutes", "how long it ran")],
        example: || json!({ "id": 42, "minutes": 25 }),
    }],
);
const FINISHED: Declared = TIMER.event("Finished");

/// A folder of the test's own, for the socket of its bus.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("bugle-{}-{next}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn socket(&self) -> PathBuf {
        self.0.join("bus")
    }

    /// A program whose session bus is the one of this folder.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env("DBUS_SESSION_BUS_ADDRESS", address(&self.socket()))
            .env("XDG_RUNTIME_DIR", &self.0);
        command
    }

    /// Runs the example `timer`, and gives what it complains of.
    fn timer(&self, args: &[&str]) -> String {
        let mut timer = self.command(example("timer"));
        let output = timer.args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    }

    fn busctl(&self, source: &str, name: &str, signature: &str, data: &str) {
        let path = format!("/{}", source.replace('.', "/"));
        let output = self
            .command("busctl")
            .args(["--user", "emit", &path, source, name, signature, data])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    fn listen(&self, what: &[&str]) -> Listener {
        let mut child = self
            .command(example("listen"))
            .args(what)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (say, lines) = channel();
        std::thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                let _ = say.send(line);
            }
        });
        let listener = Listener {
            child: Killed(child),
            lines,
        };
        listener.hears("listening");
        listener
    }

    /// Runs one of this file's `child_` tests on the bus of this folder.
    fn child_test(&self, name: &str) {
        let output = self
            .command(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", name])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn address(socket: &Path) -> String {
    format!("unix:path={}", socket.display())
}

/// An example, built by `cargo test` in the folder of the profile, above this very binary.
fn example(name: &str) -> PathBuf {
    let this = std::env::current_exe().unwrap();
    let mut paths = this
        .ancestors()
        .map(|folder| folder.join("examples").join(name));
    paths.find(|path| path.is_file()).unwrap()
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Listener {
    child: Killed,
    lines: Receiver<String>,
}

impl Listener {
    fn hears(&self, line: &str) {
        assert_eq!(self.lines.recv_timeout(SOON).as_deref(), Ok(line));
    }

    fn hears_nothing(&self) {
        let heard = self.lines.recv_timeout(A_WHILE);
        assert!(heard.is_err(), "{heard:?}");
    }

    /// How many times its threads were put to sleep, all told: it grows at each wake.
    fn sleeps(&self) -> Vec<(String, String)> {
        let tasks = format!("/proc/{}/task", self.child.0.id());
        let mut sleeps: Vec<_> = std::fs::read_dir(tasks)
            .unwrap()
            .map(|task| {
                let task = task.unwrap().path();
                let status = std::fs::read_to_string(task.join("status")).unwrap();
                let switches = status.lines().filter(|line| line.contains("ctxt_switches"));
                (task.display().to_string(), switches.collect())
            })
            .collect();
        sleeps.sort();
        sleeps
    }
}

/// A bus of the test's own.
struct Bus(Killed);

/// Starts a bus on the socket of the folder, and waits until it answers. It is `dbus-daemon`, or
/// `dbus-broker` (the default of several distributions) with `BUGLE_TEST_BUS=dbus-broker`.
fn start_bus(folder: &Folder) -> Bus {
    let mut command = match std::env::var("BUGLE_TEST_BUS").as_deref() {
        Err(_) | Ok("dbus-daemon") => {
            let mut command = folder.command("dbus-daemon");
            command
                .args(["--session", "--nofork", "--address"])
                .arg(address(&folder.socket()));
            command
        }
        Ok("dbus-broker") => {
            // It takes its socket from systemd's activation, and nothing of the environment.
            let mut command = folder.command("systemd-socket-activate");
            command
                .arg("--listen")
                .arg(folder.socket())
                .args(["-E", "DBUS_SESSION_BUS_ADDRESS", "-E", "XDG_RUNTIME_DIR"])
                .args(["dbus-broker-launch", "--scope", "user"]);
            command
        }
        Ok(other) => panic!("BUGLE_TEST_BUS: no bus called {other:?}"),
    };
    let bus = Bus(Killed(command.spawn().expect("the bus is not installed")));
    let started = Instant::now();
    let answers = || {
        let mut ask = folder.command("busctl");
        ask.args(["--user", "--timeout=5", "call", "org.freedesktop.DBus", "/"]);
        ask.args(["org.freedesktop.DBus", "GetId"]);
        ask.output().unwrap().status.success()
    };
    while !answers() {
        assert!(started.elapsed() < SOON, "the bus does not answer");
        std::thread::sleep(Duration::from_millis(20));
    }
    bus
}

impl Bus {
    /// Sends a signal to the bus: `dbus-broker` is two programs, one started by the other.
    fn signal(&self, signal: &str) {
        let bus = self.0.0.id().to_string();
        let children = std::fs::read_to_string(format!("/proc/{bus}/task/{bus}/children")).unwrap();
        let sent = Command::new("kill")
            .args([signal, &bus])
            .args(children.split_whitespace())
            .status();
        assert!(sent.unwrap().success());
    }
}

/// What the example `listen` prints of the end of a timer of 25 minutes.
fn finished(id: u32) -> String {
    format!(r#"app.timer Finished: {{"id":{id},"minutes":25}}"#)
}

#[test]
fn an_event_declared_is_announced_and_heard_and_its_description_is_the_readmes_json() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    let readme = |args: &[&str]| {
        let mut readme = folder.command(example("readme"));
        let output = readme.args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    readme(&[]);
    listener.hears(&finished(42));

    let described: serde_json::Value =
        serde_json::from_slice(&readme(&["events", "--json"])).unwrap();
    let written = include_str!("../README.md").split("```json\n").nth(1);
    let written = written.unwrap().split("```").next().unwrap();
    let written: serde_json::Value = serde_json::from_str(written).unwrap();
    assert_eq!(described, written);
}

#[test]
fn data_with_a_field_too_many_or_missing_or_of_another_kind_or_no_object_is_refused() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    folder.child_test("child_announces_what_is_not_declared");
    listener.hears_nothing();
}

#[test]
#[ignore = "run by data_with_a_field_too_many_or_missing_or_of_another_kind_or_no_object_is_refused"]
fn child_announces_what_is_not_declared() {
    for (data, why) in [
        (
            json!({ "id": 42, "minutes": 25, "label": "tea" }),
            r#""label" is not declared"#,
        ),
        (json!({ "id": 42 }), r#""minutes" is missing"#),
        (
            json!({ "id": 42, "minutes": null }),
            r#""minutes" is null, not a number"#,
        ),
        (
            json!({ "id": "42", "minutes": 25 }),
            r#""id" is a text, not a number"#,
        ),
        (
            json!({ "id": 42, "minute": 25 }),
            r#""minutes" is missing, "minute" is not declared"#,
        ),
        (json!(42), "it is a number, not an object"),
        (json!(null), "it is null, not an object"),
    ] {
        let error = bugle::emit(FINISHED, &data).expect("announced");
        assert!(matches!(error, bugle::Error::BadData(_)), "{error:?}");
        assert_eq!(
            error.to_string(),
            format!("the data is refused: Finished: {why}")
        );
    }
}

#[test]
fn a_listener_of_0_1_hears_a_program_of_0_2_and_the_other_way() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    folder.child_test("child_speaks_with_0_1");
}

#[test]
#[ignore = "run by a_listener_of_0_1_hears_a_program_of_0_2_and_the_other_way"]
fn child_speaks_with_0_1() {
    futures_lite::future::block_on(async {
        let mut before = bugle_0_1::listen("app.timer").await.unwrap();
        let mut now = bugle::listen("app.timer").await.unwrap();

        let data = json!({ "id": 42, "minutes": 25 });
        assert!(bugle::emit(FINISHED, &data).is_none());
        let heard = before.next().await.unwrap();
        assert_eq!((&*heard.source, &*heard.name), ("app.timer", "Finished"));
        assert_eq!(heard.data, data);
        assert_eq!(now.next().await.unwrap().data, data);

        // Declared nowhere, and no object: heard as it always was.
        assert!(bugle_0_1::emit("app.timer", "Paused", 42).is_none());
        let heard = now.next().await.unwrap();
        assert_eq!((&*heard.source, &*heard.name), ("app.timer", "Paused"));
        assert_eq!(heard.data, 42);
    });
}

#[test]
fn an_event_announced_is_heard_with_its_data() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    let said = folder.timer(&["start", "42", "à \"b\"\n"]);
    assert_eq!(said, "");
    listener.hears(r#"app.timer Started: {"id":42,"label":"à \"b\"\n"}"#);
}

#[test]
fn two_listeners_both_hear_it_and_a_listener_of_another_program_does_not() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let program = folder.listen(&["app.timer"]);
    let event = folder.listen(&["app.timer", "Finished"]);
    let all = folder.listen(&[]);
    let other = folder.listen(&["app.backup"]);
    folder.timer(&["start", "1"]);
    folder.timer(&["finish", "1", "25"]);
    for listener in [&program, &all] {
        listener.hears(r#"app.timer Started: {"id":1,"label":null}"#);
        listener.hears(&finished(1));
    }
    event.hears(&finished(1));
    other.hears_nothing();
    folder.busctl("app.backup", "Failed", "s", "3");
    other.hears("app.backup Failed: 3");
    all.hears("app.backup Failed: 3");
}

#[test]
fn announcing_without_a_bus_or_on_one_that_hangs_returns_and_the_program_goes_on() {
    let folder = Folder::new();
    let started = Instant::now();
    let said = folder.timer(&["clear"]);
    assert!(said.contains("cannot be used"), "{said}");
    assert!(started.elapsed() < Duration::from_secs(1));

    // It takes the connection, and never answers.
    let deaf = UnixListener::bind(folder.socket()).unwrap();
    folder.child_test("child_announces_on_a_bus_that_hangs");

    // It does not even take the connection: its line of waiting programs is full.
    drop(deaf);
    std::fs::remove_file(folder.socket()).unwrap();
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, listen, socket};
    let full = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    bind(&full, &SocketAddrUnix::new(folder.socket()).unwrap()).unwrap();
    listen(&full, 0).unwrap();
    let _first = std::os::unix::net::UnixStream::connect(folder.socket()).unwrap();
    folder.child_test("child_announces_on_a_bus_that_hangs");
    std::fs::remove_file(folder.socket()).unwrap();

    // A real one, stopped, then on its feet again.
    let bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer", "Cleared"]);
    bus.signal("-STOP");
    folder.child_test("child_announces_on_a_bus_that_hangs");
    bus.signal("-CONT");
    std::thread::sleep(A_WHILE);
    assert_eq!(folder.timer(&["clear"]), "");
    listener.hears("app.timer Cleared: {}");
}

#[test]
#[ignore = "run by announcing_without_a_bus_or_on_one_that_hangs_returns_and_the_program_goes_on"]
fn child_announces_on_a_bus_that_hangs() {
    let started = Instant::now();
    for id in 0..50 {
        let error = bugle::emit(FINISHED, json!({ "id": id, "minutes": 25 }));
        assert!(matches!(error, Some(bugle::Error::TimedOut)), "{error:?}");
    }
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(200), "{took:?}");
    assert!(took < Duration::from_secs(1), "{took:?}");
}

#[test]
fn an_event_announced_just_before_the_program_ends_is_heard() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    // Announcing is the last thing `timer` does. Many times: a race would lose one.
    for id in 0..50 {
        folder.timer(&["finish", &id.to_string(), "25"]);
    }
    for id in 0..50 {
        listener.hears(&finished(id));
    }
}

#[test]
fn a_burst_is_heard_whole() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    folder.child_test("child_announces_a_burst");
    // Fewer than a listener keeps waiting: none may be missing.
    for id in 0..200 {
        listener.hears(&finished(id));
    }
}

#[test]
#[ignore = "run by a_burst_is_heard_whole"]
fn child_announces_a_burst() {
    for id in 0..200 {
        let error = bugle::emit(FINISHED, json!({ "id": id, "minutes": 25 }));
        assert!(error.is_none(), "{id}: {error:?}");
    }
}

#[test]
fn a_program_without_a_runtime_announces() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    // `timer` has none, and `listen` none either.
    folder.timer(&["finish", "1", "25"]);
    listener.hears(&finished(1));
}

#[test]
fn a_program_with_a_runtime_announces_and_listens() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    folder.child_test("child_announces_and_listens_on_tokio");
}

#[test]
#[ignore = "run by a_program_with_a_runtime_announces_and_listens"]
fn child_announces_and_listens_on_tokio() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut events = bugle::listen("app.timer").await.unwrap();
        let reader = tokio::spawn(async move { events.next().await });
        tokio::task::yield_now().await;
        let error = bugle::emit(FINISHED, json!({ "id": 42, "minutes": 25 }));
        assert!(error.is_none(), "{error:?}");
        let event = reader.await.unwrap().unwrap();
        assert_eq!(event.data, json!({ "id": 42, "minutes": 25 }));
    });

    // The reader is dropped: its thread ends, and nothing of bugle is left.
    let listens = || {
        let mut tasks = std::fs::read_dir("/proc/self/task").unwrap();
        tasks.any(|task| {
            std::fs::read_to_string(task.unwrap().path().join("comm")).is_ok_and(|n| n == "bugle\n")
        })
    };
    let dropped = Instant::now();
    while listens() {
        assert!(
            dropped.elapsed() < SOON,
            "the listener's thread is left behind"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn data_too_large_or_not_json_is_dropped_and_the_listener_goes_on() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    let largest = format!("\"{}\"", "x".repeat(bugle::MAX_DATA - 2));
    let too_large = format!("\"{}\"", "x".repeat(bugle::MAX_DATA - 1));

    let said = folder.timer(&["start", "1", &too_large]);
    assert!(said.contains("16384 at most"), "{said}");
    listener.hears_nothing();

    folder.busctl("app.timer", "Finished", "s", &too_large);
    folder.busctl(
        "app.timer",
        "Finished",
        "s",
        &format!("\"{}\"", "x".repeat(100_000)),
    );
    folder.busctl("app.timer", "Finished", "s", "not json");
    folder.busctl("app.timer", "Finished", "s", "");
    folder.busctl("app.timer", "Finished", "s", &"[".repeat(10_000));
    // Not the form of an event: another program's business, not counted.
    folder.busctl("app.timer", "Finished", "u", "5");
    folder.busctl("app.timer", "Finished", "s", &largest);
    listener.hears(&format!("app.timer Finished: {largest}"));
    listener.hears("dropped so far: 5");
}

#[test]
fn the_bus_comes_back_and_the_listener_hears_again() {
    let folder = Folder::new();
    let bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    drop(bus);
    std::thread::sleep(A_WHILE);
    let _ = std::fs::remove_file(folder.socket());
    let _bus = start_bus(&folder);
    let started = Instant::now();
    while started.elapsed() < SOON {
        folder.timer(&["finish", "1", "25"]);
        if let Ok(line) = listener.lines.recv_timeout(Duration::from_millis(100)) {
            assert_eq!(line, finished(1));
            return;
        }
    }
    panic!("nothing heard since the bus is back");
}

#[test]
fn busctl_announces_and_is_heard() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    folder.busctl("app.timer", "Finished", "s", r#"{"id":42,"minutes":25}"#);
    listener.hears(r#"app.timer Finished: {"id":42,"minutes":25}"#);
}

#[test]
fn nothing_wakes_while_nothing_is_said() {
    let folder = Folder::new();
    let _bus = start_bus(&folder);
    let listener = folder.listen(&["app.timer"]);
    folder.timer(&["finish", "1", "25"]);
    listener.hears(&finished(1));
    std::thread::sleep(A_WHILE);
    let before = listener.sleeps();
    // Another program's event does not wake it either.
    folder.busctl("app.backup", "Failed", "s", "1");
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(listener.sleeps(), before);
}

#[test]
fn listening_without_a_bus_says_so() {
    let folder = Folder::new();
    let output = folder
        .command(example("listen"))
        .arg("app.timer")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("Unreachable"), "{said}");
}
