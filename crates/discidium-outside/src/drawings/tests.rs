use discidium_core::model::{ChannelId, UserId};
use discidium_plugin::{Author, Tone};

use super::*;

fn message(id: u64, text: &str) -> Message {
    Message {
        id: MessageId::new(id),
        channel: ChannelId::new(1),
        text: text.to_owned(),
        author: Author {
            id: UserId::new(2),
            name: "Ada".to_owned(),
            bot: false,
        },
        own: false,
    }
}

fn words(text: &str) -> Vec<Node> {
    vec![Node::Text {
        text: text.to_owned(),
        tone: Tone::Normal,
    }]
}

const SLOT: SlotName = SlotName::MessageBelow;

#[test]
fn a_message_is_drawn_once_until_something_changes() {
    let mut drawings = Drawings::default();
    let first = message(1, "hi");
    let look = drawings.look(SLOT, Some(&first));
    assert!(look.asked && look.nodes.is_empty());
    assert!(!drawings.look(SLOT, Some(&first)).asked);
    let (_, wanted) = drawings.take_wanted();
    assert_eq!(wanted.len(), 1);
    assert!(drawings.finish(&wanted[0], words("drawn")));
    let look = drawings.look(SLOT, Some(&first));
    assert_eq!((look.asked, look.nodes), (false, words("drawn")));

    let edited = drawings.look(SLOT, Some(&message(1, "changed")));
    assert_eq!((edited.asked, edited.nodes), (true, words("drawn")));
    assert!(!drawings.finish(&wanted[0], words("too late")));
    let (_, wanted) = drawings.take_wanted();
    assert!(!drawings.finish(&wanted[0], words("drawn")));

    drawings.outdate();
    assert!(drawings.look(SLOT, Some(&message(1, "changed"))).asked);
}

#[test]
fn old_drawings_are_forgotten_before_they_pile_up() {
    let mut drawings = Drawings::default();
    for id in 0..=2000 {
        drawings.look(SLOT, Some(&message(id, "hi")));
    }
    assert_eq!(drawings.done.len(), 1);
    let (forget, wanted) = drawings.take_wanted();
    assert!(forget);
    assert_eq!(wanted.len(), 1);
    assert!(!drawings.take_wanted().0);
}

#[test]
fn pieces_that_are_too_big_are_refused() {
    let text = |length: usize| format!(r#"[{{"type":"text","text":"{}"}}]"#, "a".repeat(length));
    assert_eq!(read(&text(5)).unwrap(), words("aaaaa"));
    assert!(read(&text(8001)).is_err());
    let nested = |levels: usize| {
        format!(
            "{}{}",
            r#"[{"type":"row","children":"#.repeat(levels) + "[]",
            "}]".repeat(levels)
        )
    };
    assert!(read(&nested(7)).is_ok());
    assert!(read(&nested(8)).is_err());
    let many = vec![r#"{"type":"markdown","text":"a"}"#; 201].join(",");
    assert!(read(&format!("[{many}]")).is_err());
    let faces = r#"[{"type":"people","people":[],"more":1}]"#;
    assert!(read(faces).is_err());
}
