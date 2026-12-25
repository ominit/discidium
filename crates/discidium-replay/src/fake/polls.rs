use serde_json::{Value, json};

pub fn posted(sent: &Value) -> Value {
    let answers: Vec<Value> = sent
        .get("answers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .zip(1..)
        .map(|(answer, id)| json!({"answer_id": id, "poll_media": answer.get("poll_media")}))
        .collect();
    json!({
        "question": sent.get("question"),
        "answers": answers,
        "allow_multiselect": sent.get("allow_multiselect"),
        "expiry": "2100-01-01T00:00:00.000000+00:00",
        "layout_type": 1,
        "results": {"is_finalized": false, "answer_counts": []},
    })
}

pub fn ended(mut message: Value) -> Option<Value> {
    let poll = message.get_mut("poll")?.as_object_mut()?;
    poll.insert(
        "expiry".to_owned(),
        json!("2020-01-01T00:00:00.000000+00:00"),
    );
    let results = poll.get_mut("results")?.as_object_mut()?;
    results.insert("is_finalized".to_owned(), json!(true));
    Some(message)
}
