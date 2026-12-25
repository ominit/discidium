use discidium_http::CreateMessage;
use discidium_model::ChannelId;

use super::*;

struct Shout;

impl Middleware for Shout {
    fn name(&self) -> &str {
        "shout"
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        if let Outbound::Rest(Endpoint::CreateMessage { message, .. }) = outbound {
            message.content = message.content.to_uppercase();
        }
        Decision::Continue
    }
}

struct BlockAll;

impl Middleware for BlockAll {
    fn name(&self) -> &str {
        "block-all"
    }

    fn outbound(&self, _outbound: &mut Outbound) -> Decision {
        Decision::Drop
    }
}

fn message() -> Outbound {
    Outbound::Rest(Endpoint::CreateMessage {
        channel: ChannelId::new(1),
        message: CreateMessage {
            mobile_network_type: None,
            content: "hi".to_owned(),
            nonce: None,
            tts: false,
            message_reference: None,
            allowed_mentions: None,
            flags: 0,
            attachments: Vec::new(),
            sticker_ids: Vec::new(),
            poll: None,
        },
    })
}

#[test]
fn layers_rewrite_in_order() {
    let mut outbound = message();
    run(&[Arc::new(Shout)], &mut outbound).unwrap();
    let Outbound::Rest(Endpoint::CreateMessage { message, .. }) = outbound else {
        panic!("changed kind");
    };
    assert_eq!(message.content, "HI");
}

#[test]
fn a_drop_names_the_layer_and_stops_the_chain() {
    let mut outbound = message();
    let layers: Vec<Arc<dyn Middleware>> = vec![Arc::new(BlockAll), Arc::new(Shout)];
    assert_eq!(run(&layers, &mut outbound), Err("block-all".to_owned()));
    assert_eq!(outbound, message());
}
