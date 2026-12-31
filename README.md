# bugle

**Let your programs tell each other that something happened.**

A timer ends, a backup fails, a download is done. One program sounds the bugle; whoever is
listening on the same computer hears it at once. The one that announces does not know who listens,
or whether anybody does.

> **Linux only for now.** On macOS and Windows it compiles, announces nothing, and `listen` says that
> it is not supported yet.

## In two calls

The program where it happens:

```rust
use serde_json::json;

bugle::emit("app.timer", "Finished", json!({ "id": 42, "minutes": 25 }));
```

Any other program that cares:

```rust
let mut events = bugle::listen("app.timer").await?;

while let Some(event) = events.next().await {
    println!("{} {}: {}", event.source, event.name, event.data);
    // app.timer Finished: {"id":42,"minutes":25}
}
```

An event is three things: **who** speaks (`app.timer`), **what** happened (`Finished`), and any
JSON you want to send with it.

## Why

Two programs that have nothing to do with each other usually end up connected the hard way: one is
given the address of the other, or both need a server in the middle, or one reads a file again and
again to see if it changed. That is a lot for "I'm done".

Your system already has a channel for this. bugle gives it two calls.

- **Nothing to install or run beside your program.** No server, no port, no configuration.
- **Neither side knows the other.** Add a listener, or remove one: the program that announces does
  not change.
- **It never gets in the way.** Nobody listening, no channel on this machine, a channel that hangs:
  `emit` returns, within a quarter of a second at worst, and your program goes on.
- **It costs nothing while nothing happens.** A listener sleeps until the system wakes it.
  Only a program that asks to hear everything (`listen_all`) is woken by each signal of the session.

## What it is not

- **Not a queue.** Events are live: one that nobody was listening for is gone. If you need the past,
  let the event be the ring, and ask the program for the rest.
- **Not a network.** It stays between the programs of one user, on one computer.
- **Not a proof of who speaks.** Any program of the same user can announce under any name. Take an
  event as news, never as an order.
- **Not for big data.** An event carries 16 KiB at most: send an identifier, not the file.

## Say what you announce

Whoever listens needs the names of your events, and of what they carry, before the first one comes.
If your program has a command line, let it answer one question:

```sh
timer events --json
```

```json
{
  "source": "app.timer",
  "title": "Timer",
  "events": [
    {
      "name": "Finished",
      "when": "A timer reached its end",
      "data": { "id": "the timer's number", "minutes": "how long it ran" },
      "example": { "id": 42, "minutes": 25 }
    }
  ],
  "more": "timer show <id>"
}
```

`source` and `name` are those you give to `emit`. `when` and each line of `data` are a few plain words,
`example` is what a real one carries, and `more` is the command that tells the rest, if there is one.

Answer at once: open nothing, start nothing, ask no service. It then works for a program that was never
opened, and there is no file to write nor to keep up to date. Keep the list beside your calls to
`emit`, so that one is not changed without the other.

It is a convention, not a part of the library, and a program that does not follow it is heard all the
same.

## Where it works

| System | Through | |
|---|---|---|
| Linux | a signal on the D-Bus session bus | works |
| macOS | distributed notifications | planned ([#2](https://github.com/KristenJestin/bugle/issues/2)) |
| Windows | named pipes | planned ([#3](https://github.com/KristenJestin/bugle/issues/3)) |

The calls are the same everywhere: your code names none of these.

## Without the library

On Linux an event is an ordinary D-Bus signal with one string, the JSON. A script, or a program in
any language, can announce one:

```sh
busctl --user emit /app/timer app.timer Finished s '{"id":42,"minutes":25}'
```

or watch them go by:

```sh
dbus-monitor --session "type='signal',interface='app.timer'"
```

## Install

```toml
[dependencies]
bugle = { git = "https://github.com/KristenJestin/bugle", tag = "v0.1.0" }
```

Versions follow [semantic versioning](https://semver.org). Until 1.0, a minor version may change the
calls; its notes say how.

## Licence

[MIT](LICENSE)
