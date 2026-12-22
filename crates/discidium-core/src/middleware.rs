use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::gateway::Command;

#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    Rest(Endpoint),
    Gateway(Command),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Continue,
    Drop,
}

pub trait Middleware: Send + Sync {
    fn name(&self) -> &str;

    fn outbound(&self, outbound: &mut Outbound) -> Decision;
}

pub fn run(middleware: &[Arc<dyn Middleware>], outbound: &mut Outbound) -> Result<(), String> {
    for layer in middleware {
        match layer.outbound(outbound) {
            Decision::Continue => {}
            Decision::Drop => return Err(layer.name().to_owned()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
