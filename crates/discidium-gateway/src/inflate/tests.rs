use flate2::{Compress, Compression, FlushCompress};

use super::*;

fn compress_messages(messages: &[&str]) -> Vec<Vec<u8>> {
    let mut compress = Compress::new(Compression::default(), true);
    messages
        .iter()
        .map(|message| {
            let mut out = Vec::with_capacity(message.len() + 64);
            compress
                .compress_vec(message.as_bytes(), &mut out, FlushCompress::Sync)
                .unwrap();
            out
        })
        .collect()
}

#[test]
fn inflates_a_shared_stream_across_messages() {
    let messages = [r#"{"op":10}"#, r#"{"op":11}"#, r#"{"op":0,"t":"X"}"#];
    let frames = compress_messages(&messages);
    let mut inflater = Inflater::default();
    for (frame, expected) in frames.iter().zip(messages) {
        assert_eq!(inflater.push(frame).unwrap().as_deref(), Some(expected));
    }
}

#[test]
fn waits_for_the_suffix_before_inflating() {
    let frames = compress_messages(&[r#"{"op":10,"d":{"heartbeat_interval":1}}"#]);
    let frame = frames.first().unwrap();
    let (head, tail) = frame.split_at(frame.len() / 2);
    let mut inflater = Inflater::default();
    assert_eq!(inflater.push(head).unwrap(), None);
    assert_eq!(
        inflater.push(tail).unwrap().as_deref(),
        Some(r#"{"op":10,"d":{"heartbeat_interval":1}}"#)
    );
}

#[test]
fn inflates_payloads_larger_than_the_first_guess() {
    let big = format!(r#"{{"data":"{}"}}"#, "a".repeat(200_000));
    let frames = compress_messages(&[&big]);
    let mut inflater = Inflater::default();
    assert_eq!(inflater.push(frames.first().unwrap()).unwrap(), Some(big));
}
