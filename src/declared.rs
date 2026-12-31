use serde_json::{Value, json};

use crate::{Error, MAX_DATA, names};

/// A program and all it announces, declared once as a `const`:
///
/// ```
/// use bugle::{Declared, Description, Program};
/// use serde_json::json;
///
/// const TIMER: Program = Program::new(
///     "app.timer",
///     "Timer",
///     &[Description {
///         name: "Finished",
///         when: "A timer reached its end",
///         data: &[("id", "the timer's number"), ("label?", "what it is for")],
///         example: || json!({ "id": 42, "label": "tea" }),
///     }],
/// );
/// const FINISHED: Declared = TIMER.event("Finished");
///
/// TIMER.check().unwrap();
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Program {
    source: &'static str,
    title: &'static str,
    events: &'static [Description],
    more: Option<&'static str>,
}

/// One event, as its [`Program`] describes it.
#[derive(Debug, Clone, Copy)]
pub struct Description {
    /// One word, of letters, digits and `_`: `Finished`.
    pub name: &'static str,
    /// When it comes, in a few plain words.
    pub when: &'static str,
    /// Its fields, each with a few plain words; none is `&[]`. One whose name ends with `?`
    /// (`"label?"`) is announced without the `?`, and may be absent or null.
    pub data: &'static [(&'static str, &'static str)],
    /// What a real one carries, every field shown; `|| json!({})` if it has none. What is announced
    /// is held to it: a number where it shows a number, a text where it shows a text.
    pub example: fn() -> Value,
}

/// An event that can be announced with [`emit`](crate::emit). Only [`Program::event`] gives one.
#[derive(Debug, Clone, Copy)]
pub struct Declared {
    pub(crate) source: &'static str,
    pub(crate) event: &'static Description,
}

impl Program {
    /// The program `source`, two words or more separated by dots (`app.timer`), of letters, digits
    /// and `_`; what people call it; and its events.
    ///
    /// # Panics
    ///
    /// If a name is not one a system would carry. In a `const` this is an error of compilation:
    ///
    /// ```compile_fail
    /// const TIMER: bugle::Program = bugle::Program::new("my-app.timer", "Timer", &[]);
    /// ```
    pub const fn new(
        source: &'static str,
        title: &'static str,
        events: &'static [Description],
    ) -> Self {
        if !names::is_source(source) {
            panic!("{}", names::NOT_A_SOURCE);
        }
        let mut at = 0;
        while at < events.len() {
            if !names::is_event(events[at].name) {
                panic!("{}", names::NOT_AN_EVENT);
            }
            at += 1;
        }
        Self {
            source,
            title,
            events,
            more: None,
        }
    }

    /// The command that tells the rest: `timer show <id>`.
    pub const fn more(mut self, command: &'static str) -> Self {
        self.more = Some(command);
        self
    }

    /// The event declared under this name, to announce it. Keep it in a `const`.
    ///
    /// # Panics
    ///
    /// If none is. In a `const` this is an error of compilation:
    ///
    /// ```compile_fail
    /// const TIMER: bugle::Program = bugle::Program::new("app.timer", "Timer", &[]);
    /// const FINISHED: bugle::Declared = TIMER.event("Finished");
    /// ```
    pub const fn event(&self, name: &str) -> Declared {
        let events = self.events;
        let mut at = 0;
        while at < events.len() {
            if names::same(events[at].name, name) {
                return Declared {
                    source: self.source,
                    event: &events[at],
                };
            }
            at += 1;
        }
        panic!("the program declares no event of this name")
    }

    /// What the program announces, as `<command> events --json` prints it.
    pub fn describe(&self) -> Value {
        let events: Vec<Value> = self.events.iter().map(Description::describe).collect();
        let mut said = json!({ "source": self.source, "title": self.title, "events": events });
        if let Some(more) = self.more {
            said["more"] = more.into();
        }
        said
    }

    /// Whether each example is what its event declares, every field shown: for a test of the program.
    pub fn check(&self) -> Result<(), Error> {
        for event in self.events {
            event.written(&(event.example)(), true)?;
        }
        Ok(())
    }
}

impl Description {
    /// The data as JSON, if it is what the event declares. `whole`: no field may be absent.
    pub(crate) fn written(
        &self,
        data: &impl serde::Serialize,
        whole: bool,
    ) -> Result<String, Error> {
        let bad = |why: String| Error::BadData(format!("{}: {why}", self.name));
        let json = serde_json::to_string(data).map_err(|error| bad(error.to_string()))?;
        if json.len() > MAX_DATA {
            return Err(Error::TooLarge(json.len()));
        }
        let data: Value = serde_json::from_str(&json).map_err(|error| bad(error.to_string()))?;
        let Value::Object(given) = &data else {
            return Err(bad(format!("it is {}, not an object", kind(&data))));
        };

        let example = (self.example)();
        let mut wrong = Vec::new();
        for (field, _) in self.data {
            let (field, optional) = read(field);
            let value = given.get(field);
            if optional && !whole && value.is_none_or(Value::is_null) {
                continue;
            }
            match (value, example.get(field)) {
                (_, None | Some(Value::Null)) => {
                    wrong.push(format!("the example shows no {field:?}"));
                }
                (None, _) => wrong.push(format!("{field:?} is missing")),
                (Some(value), Some(shown)) if kind(value) != kind(shown) => {
                    wrong.push(format!("{field:?} is {}, not {}", kind(value), kind(shown)));
                }
                _ => {}
            }
        }
        for field in given.keys() {
            if !self.data.iter().any(|(name, _)| read(name).0 == field) {
                wrong.push(format!("{field:?} is not declared"));
            }
        }
        if wrong.is_empty() {
            Ok(json)
        } else {
            Err(bad(wrong.join(", ")))
        }
    }

    fn describe(&self) -> Value {
        let fields = self.data.iter().map(|&(field, words)| match read(field) {
            (field, true) => (field, format!("{words} (may be absent)")),
            (field, false) => (field, words.to_owned()),
        });
        let data: Value = fields.collect();
        json!({ "name": self.name, "when": self.when, "data": data, "example": (self.example)() })
    }
}

/// The name of a field as it was declared, and whether it may be absent.
fn read(field: &str) -> (&str, bool) {
    match field.strip_suffix('?') {
        Some(field) => (field, true),
        None => (field, false),
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a yes or no",
        Value::Number(_) => "a number",
        Value::String(_) => "a text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTED: Description = Description {
        name: "Started",
        when: "A timer was started",
        data: &[("id", "the timer's number"), ("label?", "what it is for")],
        example: || json!({ "id": 42, "label": "tea" }),
    };
    const CLEARED: Description = Description {
        name: "Cleared",
        when: "Every timer was removed",
        data: &[],
        example: || json!({}),
    };

    #[test]
    fn a_name_emit_would_have_refused_is_refused_as_it_is_declared() {
        let refused = |declare: fn() -> Program| {
            let panic = std::panic::catch_unwind(declare).unwrap_err();
            let said = panic.downcast_ref::<String>().cloned();
            said.unwrap_or_else(|| panic.downcast_ref::<&str>().unwrap().to_string())
        };
        let said = refused(|| Program::new("my-app.timer", "Timer", &[STARTED]));
        assert!(said.contains("two words or more"), "{said}");
        const DASH: Description = Description {
            name: "Just-Finished",
            ..STARTED
        };
        let said = refused(|| Program::new("app.timer", "Timer", &[STARTED, DASH]));
        assert!(said.contains("one word"), "{said}");
    }

    #[test]
    fn macos_and_windows_compile_and_describe() {
        const TIMER: Program = Program::new("app.timer", "Timer", &[STARTED, CLEARED]);
        assert_eq!(
            TIMER.describe(),
            json!({
                "source": "app.timer",
                "title": "Timer",
                "events": [
                    {
                        "name": "Started",
                        "when": "A timer was started",
                        "data": {
                            "id": "the timer's number",
                            "label": "what it is for (may be absent)",
                        },
                        "example": { "id": 42, "label": "tea" },
                    },
                    {
                        "name": "Cleared",
                        "when": "Every timer was removed",
                        "data": {},
                        "example": {},
                    },
                ],
            })
        );
    }

    #[test]
    fn an_example_that_is_not_what_its_event_declares_is_found_by_check() {
        const RIGHT: Program = Program::new("app.timer", "Timer", &[STARTED, CLEARED]);
        assert!(RIGHT.check().is_ok());

        // Left out where it is announced, a field that may be absent is still to be shown.
        const NOT_SHOWN: Description = Description {
            example: || json!({ "id": 42 }),
            ..STARTED
        };
        const TOO_MANY: Description = Description {
            example: || json!({ "id": 42 }),
            ..CLEARED
        };
        const SHORT: Program = Program::new("app.timer", "Timer", &[CLEARED, NOT_SHOWN]);
        const LONG: Program = Program::new("app.timer", "Timer", &[STARTED, TOO_MANY]);
        let said = SHORT.check().unwrap_err().to_string();
        assert!(
            said.contains(r#"Started: the example shows no "label""#),
            "{said}"
        );
        let said = LONG.check().unwrap_err().to_string();
        assert!(said.contains(r#"Cleared: "id" is not declared"#), "{said}");
    }

    #[test]
    fn each_value_is_of_the_kind_its_example_shows() {
        const ALL: Description = Description {
            name: "All",
            when: "Never",
            data: &[
                ("n", ""),
                ("t", ""),
                ("b", ""),
                ("l", ""),
                ("o", ""),
                ("maybe?", ""),
            ],
            example: || json!({ "n": 1, "t": "", "b": true, "l": [1], "o": {}, "maybe": 1 }),
        };
        let good = json!({ "n": -2.5, "t": "x", "b": false, "l": ["x"], "o": { "x": 1 } });
        assert!(ALL.written(&good, false).is_ok());
        let kinds = [
            json!(1),
            json!("1"),
            json!(true),
            json!([]),
            json!({}),
            json!(null),
        ];
        for (at, field) in ["n", "t", "b", "l", "o"].into_iter().enumerate() {
            for (other, value) in kinds.iter().enumerate() {
                let mut data = good.clone();
                data[field] = value.clone();
                assert_eq!(ALL.written(&data, false).is_ok(), at == other, "{data}");
            }
        }
        for (maybe, right) in [(json!(null), true), (json!(2), true), (json!("2"), false)] {
            let mut data = good.clone();
            data["maybe"] = maybe;
            assert_eq!(ALL.written(&data, false).is_ok(), right, "{data}");
        }
    }
}
