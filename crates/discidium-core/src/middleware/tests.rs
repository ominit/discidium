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

struct Slow;

impl Middleware for Slow {
    fn name(&self) -> &str {
        "slow"
    }

    fn request<'a>(&'a self, endpoint: &'a mut Endpoint) -> Option<Answer<'a>> {
        Some(Box::pin(async move {
            tokio::task::yield_now().await;
            if let Endpoint::CreateMessage { message, .. } = endpoint {
                message.content.push_str(" later");
            }
            Decision::Continue
        }))
    }
}

struct BlockAll;

impl Middleware for BlockAll {
    fn name(&self) -> &str {
        "block-all"
    }

    fn outbound(&self, _outbound: &mut Outbound) -> Decision {
        Decision::Drop {
            why: Some("not today".to_owned()),
        }
    }
}

fn layers(stack: Vec<Arc<dyn Middleware>>) -> Layers {
    let layers = Layers::default();
    layers.set(stack);
    layers
}

fn message() -> Endpoint {
    Endpoint::CreateMessage {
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
    }
}

async fn sent(layers: &Layers) -> String {
    let Endpoint::CreateMessage { message, .. } = layers.run_request(message()).await.unwrap()
    else {
        panic!("changed kind");
    };
    message.content
}

#[tokio::test]
async fn layers_rewrite_in_order_and_may_take_their_time() {
    let layers = layers(vec![Arc::new(Slow), Arc::new(Shout)]);
    assert_eq!(sent(&layers).await, "HI later");
}

#[tokio::test]
async fn a_drop_names_the_layer_and_stops_the_chain() {
    let mut outbound = Outbound::Rest(message());
    let layers = layers(vec![Arc::new(BlockAll), Arc::new(Shout)]);
    let error = layers.run(&mut outbound).unwrap_err();
    assert_eq!(
        error.to_string(),
        "blocked by the block-all plugin: not today"
    );
    assert_eq!(outbound, Outbound::Rest(message()));
    assert!(layers.run_request(message()).await.is_err());
}

#[tokio::test]
async fn layers_change_for_everyone_who_holds_them() {
    let layers = layers(Vec::new());
    let held = layers.clone();
    assert_eq!(sent(&held).await, "hi");
    layers.set([Arc::new(Shout) as Arc<dyn Middleware>]);
    assert_eq!(sent(&held).await, "HI");
}
