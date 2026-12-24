//! Prints the events of a program, one event of a program, or all: `listen [app.timer [Finished]]`.

fn main() -> Result<(), bugle::Error> {
    futures_lite::future::block_on(async {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut events = match args.as_slice() {
            [] => bugle::listen_all().await?,
            [source] => bugle::listen(source).await?,
            [source, name, ..] => bugle::listen_event(source, name).await?,
        };
        println!("listening");
        while let Some(event) = events.next().await {
            println!("{} {}: {}", event.source, event.name, event.data);
            if events.dropped() > 0 {
                println!("dropped so far: {}", events.dropped());
            }
        }
        Ok(())
    })
}
