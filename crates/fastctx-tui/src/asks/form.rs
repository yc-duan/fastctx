//! A form an MCP server asks the user to fill in, read from its schema
//! where that is one that can be shown: an object of flat fields, as MCP
//! elicitation allows. What the user gave is written under each field's
//! own name, not the title shown for it.

use serde_json::{Map, Value, json};

use crate::words::Words;

/// One choice of a field that is chosen from.
#[derive(Clone, Debug)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct Field {
    /// Its key in the answer.
    pub name: String,
    /// What it is called where it is shown.
    pub title: String,
    pub description: String,
    pub required: bool,
    pub kind: FieldKind,
}

#[derive(Clone, Debug)]
pub enum FieldKind {
    /// Typed; `date_time` where it is a date and a time, sent as RFC 3339.
    Text {
        date_time: bool,
        value: String,
    },
    Number {
        integer: bool,
        value: String,
    },
    Boolean {
        value: bool,
    },
    One {
        options: Vec<Choice>,
        value: Option<String>,
    },
    Many {
        options: Vec<Choice>,
        value: Vec<String>,
    },
}

/// What the user gave for one field.
pub enum Given {
    Typed(String),
    On(bool),
    /// The values chosen: at most one for a field that takes one.
    Chosen(Vec<String>),
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

/// What a field is chosen from, where its schema lists choices.
fn choices(schema: &Map<String, Value>) -> Option<Vec<Choice>> {
    let titled =
        schema.get("oneOf").and_then(Value::as_array).or_else(|| schema.get("anyOf").and_then(Value::as_array));
    if let Some(titled) = titled {
        return Some(
            titled
                .iter()
                .map(|option| {
                    let value = text(option.get("const")).unwrap_or_default();
                    Choice { label: text(option.get("title")).unwrap_or_else(|| value.clone()), value }
                })
                .collect(),
        );
    }
    let listed = schema.get("enum").and_then(Value::as_array)?;
    let names = schema.get("enumNames").and_then(Value::as_array);
    Some(
        listed
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let value = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
                let label = names.and_then(|names| text(names.get(index))).unwrap_or_else(|| value.clone());
                Choice { value, label }
            })
            .collect(),
    )
}

/// The fields of a form; none where its schema is not one that is shown.
pub fn fields(schema: Option<&Value>) -> Option<Vec<Field>> {
    let schema = schema?.as_object()?;
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return None;
    }
    let required: Vec<&str> =
        schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let mut fields = Vec::new();
    for (name, raw) in schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
        let empty = Map::new();
        let f = raw.as_object().unwrap_or(&empty);
        let kind = match (f.get("type").and_then(Value::as_str), choices(f)) {
            (Some("array"), _) => {
                let options = choices(f.get("items").and_then(Value::as_object).unwrap_or(&empty))?;
                let value = f
                    .get("default")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                FieldKind::Many { options, value }
            }
            (_, Some(options)) => FieldKind::One { options, value: text(f.get("default")) },
            (Some("string"), None) => FieldKind::Text {
                date_time: f.get("format").and_then(Value::as_str) == Some("date-time"),
                value: text(f.get("default")).unwrap_or_default(),
            },
            (Some(kind @ ("number" | "integer")), None) => FieldKind::Number {
                integer: kind == "integer",
                value: f.get("default").filter(|value| value.is_number()).map(Value::to_string).unwrap_or_default(),
            },
            (Some("boolean"), None) => FieldKind::Boolean { value: f.get("default") == Some(&Value::Bool(true)) },
            _ => return None,
        };
        fields.push(Field {
            name: name.clone(),
            title: text(f.get("title")).unwrap_or_else(|| name.clone()),
            description: text(f.get("description")).unwrap_or_default(),
            required: required.contains(&name.as_str()),
            kind,
        });
    }
    Some(fields)
}

/// The answers under their fields' names, or why they cannot go as they
/// stand: one that is needed is not given, or a number does not read as
/// one. One not needed and not given is left out.
pub fn content(fields: &[Field], given: impl Fn(usize) -> Given, words: &Words) -> Result<Map<String, Value>, String> {
    let mut content = Map::new();
    for (index, field) in fields.iter().enumerate() {
        let value = match (&field.kind, given(index)) {
            (FieldKind::Text { date_time, .. }, Given::Typed(typed)) if !typed.is_empty() => {
                Some(json!(if *date_time { date_time_of(&typed) } else { typed }))
            }
            (FieldKind::Number { integer, .. }, Given::Typed(typed)) if !typed.trim().is_empty() => {
                let typed = typed.trim();
                let number = match typed.parse::<i64>() {
                    Ok(whole) => json!(whole),
                    Err(_) if *integer => return Err(words.ask_not_number(&field.title)),
                    Err(_) => match typed.parse::<f64>() {
                        Ok(number) if number.is_finite() => json!(number),
                        _ => return Err(words.ask_not_number(&field.title)),
                    },
                };
                Some(number)
            }
            (FieldKind::Boolean { .. }, Given::On(on)) => Some(json!(on)),
            (FieldKind::One { .. }, Given::Chosen(chosen)) => chosen.into_iter().next().map(|chosen| json!(chosen)),
            (FieldKind::Many { .. }, Given::Chosen(chosen)) if !chosen.is_empty() || !field.required => {
                Some(json!(chosen))
            }
            _ => None,
        };
        match value {
            Some(value) => {
                content.insert(field.name.clone(), value);
            }
            None if field.required => return Err(words.ask_required_of(&field.title)),
            None => {}
        }
    }
    Ok(content)
}

/// A date and a time as RFC 3339, where what was typed reads as one in the
/// computer's own time zone; as typed otherwise.
fn date_time_of(typed: &str) -> String {
    let typed = typed.trim();
    if typed.parse::<jiff::Timestamp>().is_ok() {
        return typed.to_string();
    }
    typed
        .replace('T', " ")
        .parse::<jiff::civil::DateTime>()
        .ok()
        .and_then(|civil| civil.to_zoned(jiff::tz::TimeZone::system()).ok())
        .map(|zoned| zoned.timestamp().to_string())
        .unwrap_or_else(|| typed.to_string())
}
