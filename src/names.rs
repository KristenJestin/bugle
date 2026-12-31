use crate::Error;

const LONGEST: usize = 255;

pub(crate) const NOT_A_SOURCE: &str = "cannot name a program: two words or more separated by dots, \
     like \"app.timer\", each of letters, digits and '_' (no accent, no dash), none starting with a \
     digit, 255 characters at most";
pub(crate) const NOT_AN_EVENT: &str = "cannot name an event: one word, like \"Finished\", of letters, \
     digits and '_' (no accent, no dash, no dot), not starting with a digit, 255 characters at most";

/// `app.timer`: the same rule on every system, so that a name good on one is good on all.
pub(crate) const fn is_source(name: &str) -> bool {
    words(name) >= 2
}

/// `Finished`.
pub(crate) const fn is_event(name: &str) -> bool {
    words(name) == 1
}

pub(crate) fn source(name: &str) -> Result<(), Error> {
    if is_source(name) {
        return Ok(());
    }
    Err(Error::BadName(format!("{name:?} {NOT_A_SOURCE}")))
}

pub(crate) fn event(name: &str) -> Result<(), Error> {
    if is_event(name) {
        return Ok(());
    }
    Err(Error::BadName(format!("{name:?} {NOT_AN_EVENT}")))
}

/// How many words, separated by dots; 0 if one of them is not right. Byte by byte, as a `const` must.
const fn words(name: &str) -> usize {
    let bytes = name.as_bytes();
    if bytes.len() > LONGEST {
        return 0;
    }
    let mut words = 1;
    let mut starts = true;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => starts = false,
            b'0'..=b'9' if !starts => {}
            b'.' if !starts => {
                words += 1;
                starts = true;
            }
            _ => return 0,
        }
        at += 1;
    }
    if starts { 0 } else { words }
}

/// `==`, which a `const` does not have.
pub(crate) const fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let mut at = 0;
    while at < one.len() {
        if one[at] != other[at] {
            return false;
        }
        at += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_the_bus_would_refuse_is_refused_with_what_is_allowed() {
        for good in ["app.timer", "a.b.c", "app_1._x"] {
            assert!(source(good).is_ok(), "{good}");
        }
        let long = format!("app.{}", "x".repeat(252));
        for bad in [
            "",
            "timer",
            "my-app.timer",
            "app.",
            ".timer",
            "app..timer",
            "app.1st",
            "app.é",
            &long,
        ] {
            let said = source(bad).unwrap_err().to_string();
            assert!(said.contains("two words or more"), "{said}");
        }
        assert!(event("Finished").is_ok());
        for bad in ["", "Just-Finished", "a.b", "1st", "It is"] {
            let said = event(bad).unwrap_err().to_string();
            assert!(said.contains("one word"), "{said}");
        }
    }
}
