use std::sync::mpsc::Sender;
use std::time::Duration;

use discidium_core::http::web_build_number;
use discidium_core::net::Transport;
use tokio::runtime::Handle;
use tokio::time::timeout;
use tracing::warn;

use crate::state::{Inbox, Wake};

const PATIENCE: Duration = Duration::from_secs(5);

pub fn look_up(
    runtime: &Handle,
    transport: Transport,
    page: String,
    inbox: Sender<Inbox>,
    wake: Wake,
) {
    runtime.spawn(async move {
        let build = match timeout(PATIENCE, web_build_number(&transport, &page)).await {
            Ok(Ok(build)) => Some(build),
            Ok(Err(error)) => {
                warn!(%error, "could not read Discord's build number");
                None
            }
            Err(_elapsed) => {
                warn!("timed out reading Discord's build number");
                None
            }
        };
        if inbox.send(Inbox::WebBuild(build)).is_ok() {
            wake();
        }
    });
}
