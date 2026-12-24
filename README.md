# bugle

One program announces that something happened; any other program of the same user can hear it.
Neither knows the other.

```rust
// in the program where it happens
bugle::emit("app.piano", "SessionEnded", json!({ "session": 42, "score": 71 }));

// in any program that cares
let mut events = bugle::listen("app.piano").await?;
```

- **Nothing to install, nothing to run**: it speaks the system's own channel. On Linux, a signal on
  the D-Bus session bus.
- **Live**: an event nobody is listening for is gone.
- **Harmless to the program that announces**: with no listener and no bus, it goes on.

Linux comes first, then macOS and Windows behind the same calls.

Nothing works yet: the first version is being written.

## Licence

MIT
