use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

const VERSIONS: u64 = 1;
const DATA_VERSION: u8 = 3 << 3;

pub fn save(saved: &Value, wanted: &Value, based_on: Option<u64>) -> Option<(Value, Value)> {
    let decode = |value: &Value| STANDARD.decode(value.as_str().unwrap_or_default()).ok();
    let current = decode(saved)?;
    let version = version(&current);
    if based_on.is_some_and(|based_on| based_on != version) {
        return Some((
            saved.clone(),
            json!({ "settings": saved, "out_of_date": true }),
        ));
    }
    let changes = decode(wanted)?;
    let changed: Vec<u64> = fields(&changes)?.into_iter().map(|(tag, _)| tag).collect();
    let mut merged = Vec::new();
    for (tag, bytes) in fields(&current)? {
        if tag != VERSIONS && !changed.contains(&tag) {
            merged.extend(bytes);
        }
    }
    merged.extend(changes);
    let mut versions = vec![DATA_VERSION];
    write_varint(version + 1, &mut versions);
    merged.push(10);
    write_varint(u64::try_from(versions.len()).ok()?, &mut merged);
    merged.extend(versions);
    let settings = json!(STANDARD.encode(merged));
    Some((
        settings.clone(),
        json!({ "settings": settings, "out_of_date": false }),
    ))
}

fn version(settings: &[u8]) -> u64 {
    fields(settings)
        .into_iter()
        .flatten()
        .find(|(tag, _)| *tag == VERSIONS)
        .and_then(|(_, bytes)| {
            let (_, start) = read_varint(&bytes, 0)?;
            let (_, start) = read_varint(&bytes, start)?;
            Some(read_varint(&bytes, start + 1)?.0)
        })
        .unwrap_or_default()
}

fn fields(message: &[u8]) -> Option<Vec<(u64, Vec<u8>)>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < message.len() {
        let (key, value) = read_varint(message, at)?;
        let end = match key & 7 {
            0 => read_varint(message, value)?.1,
            1 => value + 8,
            2 => {
                let (length, start) = read_varint(message, value)?;
                start.checked_add(usize::try_from(length).ok()?)?
            }
            5 => value + 4,
            _ => return None,
        };
        found.push((key >> 3, message.get(at..end)?.to_vec()));
        at = end;
    }
    Some(found)
}

fn read_varint(bytes: &[u8], mut at: usize) -> Option<(u64, usize)> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(at)?;
        at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, at));
        }
    }
    None
}

fn write_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let [low, ..] = value.to_le_bytes();
        value >>= 7;
        if value == 0 {
            out.push(low & 0x7f);
            return;
        }
        out.push(low | 0x80);
    }
}

#[cfg(test)]
mod tests;
