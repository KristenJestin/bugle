use std::fmt;

/// Why an event was not announced, or why listening is not possible.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The name of a program or of an event that no system would carry.
    BadName(String),
    /// The data cannot be written as JSON, or is not what the event declares.
    BadData(String),
    /// The data, once written as JSON, is this many bytes: more than [`MAX_DATA`](crate::MAX_DATA).
    TooLarge(usize),
    /// The system's channel is not there, or it refused.
    Unreachable(String),
    /// The system's channel is there and does not answer.
    TimedOut,
    /// bugle does not work on this system yet.
    Unsupported,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadName(why) => f.write_str(why),
            Self::BadData(why) => write!(f, "the data is refused: {why}"),
            Self::TooLarge(size) => write!(
                f,
                "the data is {size} bytes of JSON, {} at most: send an identifier instead",
                crate::MAX_DATA
            ),
            Self::Unreachable(why) => write!(f, "the system's channel cannot be used: {why}"),
            Self::TimedOut => f.write_str("the system's channel does not answer"),
            Self::Unsupported => f.write_str("bugle does not work on this system yet"),
        }
    }
}

impl std::error::Error for Error {}
