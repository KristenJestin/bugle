//! A system bugle does not work on yet: nothing is announced, and listening says so.

use crate::{Error, Events, Filter};

pub(crate) fn emit(_source: &str, _name: &str, _data: &str) -> Result<(), Error> {
    Err(Error::Unsupported)
}

pub(crate) fn listen(_filter: Filter) -> Result<Events, Error> {
    Err(Error::Unsupported)
}
