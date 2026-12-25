use serde_json::{Value, json};

pub fn changed(mut before: Value, changes: Option<&Value>) -> Value {
    let changes = changes.and_then(Value::as_object);
    if let Some(fields) = before.as_object_mut() {
        for (name, value) in changes.into_iter().flatten() {
            let is_picture = value
                .as_str()
                .is_some_and(|value| value.starts_with("data:image/"));
            let value = if is_picture {
                json!("new")
            } else {
                value.clone()
            };
            fields.insert(name.clone(), value);
        }
    }
    before
}
