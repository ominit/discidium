use std::sync::Arc;

use discidium_core::http::Endpoint;
use discidium_core::{Answer, Decision, Middleware};

pub struct Held {
    name: String,
}

impl Held {
    pub fn layer(name: String) -> Arc<dyn Middleware> {
        Arc::new(Self { name })
    }
}

impl Middleware for Held {
    fn name(&self) -> &str {
        &self.name
    }

    fn request<'a>(&'a self, endpoint: &'a mut Endpoint) -> Option<Answer<'a>> {
        endpoint.written()?;
        Some(Box::pin(std::future::ready(Decision::Drop {
            why: Some("it isn't running, and you chose to hold messages until it is".to_owned()),
        })))
    }
}
