use crate::Error;

const LONGEST: usize = 255;

/// `app.timer`: the same rule on every system, so that a name good on one is good on all.
pub(crate) fn source(name: &str) -> Result<(), Error> {
    let words = name.split('.');
    if name.len() <= LONGEST && words.clone().count() >= 2 && words.into_iter().all(is_word) {
        return Ok(());
    }
    Err(Error::BadName(format!(
        "{name:?} cannot name a program: two words or more separated by dots, like \"app.timer\", \
         each of letters, digits and '_' (no accent, no dash), none starting with a digit, \
         {LONGEST} characters at most"
    )))
}

/// `Finished`.
pub(crate) fn event(name: &str) -> Result<(), Error> {
    if name.len() <= LONGEST && is_word(name) {
        return Ok(());
    }
    Err(Error::BadName(format!(
        "{name:?} cannot name an event: one word, like \"Finished\", of letters, digits and '_' \
         (no accent, no dash, no dot), not starting with a digit, {LONGEST} characters at most"
    )))
}

fn is_word(word: &str) -> bool {
    !word.starts_with(|c: char| c.is_ascii_digit())
        && !word.is_empty()
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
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
