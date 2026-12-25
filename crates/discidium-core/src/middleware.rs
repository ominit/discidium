use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

use discidium_http::Endpoint;
use discidium_model::gateway::Command;

use crate::Error;

#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    Rest(Endpoint),
    Gateway(Command),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Continue,
    Drop { why: Option<String> },
}

pub type Answer<'a> = Pin<Box<dyn Future<Output = Decision> + Send + 'a>>;

pub trait Middleware: Send + Sync {
    fn name(&self) -> &str;

    fn outbound(&self, _outbound: &mut Outbound) -> Decision {
        Decision::Continue
    }

    fn request<'a>(&'a self, _endpoint: &'a mut Endpoint) -> Option<Answer<'a>> {
        None
    }
}

type Stack = Arc<[Arc<dyn Middleware>]>;

#[derive(Clone, Default)]
pub struct Layers {
    stack: Arc<RwLock<Stack>>,
}

impl Layers {
    pub fn set(&self, layers: impl IntoIterator<Item = Arc<dyn Middleware>>) {
        *self.stack.write().unwrap_or_else(PoisonError::into_inner) = layers.into_iter().collect();
    }

    fn stack(&self) -> Stack {
        Arc::clone(&self.stack.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn run(&self, outbound: &mut Outbound) -> Result<(), Error> {
        for layer in self.stack().iter() {
            settle(layer.as_ref(), layer.outbound(outbound))?;
        }
        Ok(())
    }

    pub(crate) async fn run_request(&self, endpoint: Endpoint) -> Result<Endpoint, Error> {
        let mut outbound = Outbound::Rest(endpoint);
        self.run(&mut outbound)?;
        let Outbound::Rest(mut endpoint) = outbound else {
            return Err(Error::Blocked {
                by: "a plugin that turned a request into a gateway command".to_owned(),
                why: None,
            });
        };
        for layer in self.stack().iter() {
            if let Some(answer) = layer.request(&mut endpoint) {
                settle(layer.as_ref(), answer.await)?;
            }
        }
        Ok(endpoint)
    }
}

fn settle(layer: &dyn Middleware, decision: Decision) -> Result<(), Error> {
    match decision {
        Decision::Continue => Ok(()),
        Decision::Drop { why } => Err(Error::Blocked {
            by: layer.name().to_owned(),
            why,
        }),
    }
}

#[cfg(test)]
mod tests;
