use super::*;

fn encoded(bytes: &[u8]) -> Value {
    json!(STANDARD.encode(bytes))
}

fn decoded(value: &Value) -> Vec<(u64, Vec<u8>)> {
    fields(&STANDARD.decode(value.as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn a_change_replaces_only_the_fields_it_names() {
    let (saved, _) = save(&json!(""), &encoded(&[18, 1, 7, 50, 1, 8]), None).unwrap();
    let (saved, reply) = save(&saved, &encoded(&[50, 2, 9, 9]), Some(1)).unwrap();
    assert_eq!(reply["out_of_date"], false);
    assert_eq!(
        decoded(&saved),
        [
            (2, vec![18, 1, 7]),
            (6, vec![50, 2, 9, 9]),
            (1, vec![10, 2, 24, 2]),
        ]
    );
}

#[test]
fn a_change_based_on_an_older_version_is_dropped() {
    let (saved, _) = save(&json!(""), &encoded(&[18, 1, 7]), None).unwrap();
    let (after, reply) = save(&saved, &encoded(&[18, 1, 9]), Some(0)).unwrap();
    assert_eq!(after, saved);
    assert_eq!(reply, json!({"settings": saved, "out_of_date": true}));
}
