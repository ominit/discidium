use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use discidium_core::http::{self, WebApp};
use discidium_core::net::Transport;
use discidium_core::{AccountKind, ClientProperties, Liveness};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::timeout;
use tracing::warn;

use crate::private_file;
use crate::state::{Inbox, Wake};

const PATIENCE: Duration = Duration::from_secs(5);

pub struct Visit {
    pub app: WebApp,
    pub transport: Transport,
    pub properties: ClientProperties,
    pub installation_file: Option<PathBuf>,
}

#[derive(Clone)]
pub struct Pending(watch::Receiver<Option<ClientProperties>>);

impl Pending {
    pub fn notify(&self, runtime: &Handle, inbox: Sender<Inbox>, wake: Wake) {
        let mut pending = self.0.clone();
        runtime.spawn(async move {
            let properties = pending
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|value| value.clone());
            if let Some(properties) = properties
                && inbox.send(Inbox::Properties(Box::new(properties))).is_ok()
            {
                wake();
            }
        });
    }
}

pub fn visit(runtime: &Handle, visit: Visit) -> Pending {
    let (ready, pending) = watch::channel(None);
    runtime.spawn(async move {
        let Visit {
            app,
            transport,
            mut properties,
            installation_file,
        } = visit;
        if let Some(build) = within(app.build_number(&transport), "build number").await {
            properties.client_build_number = build;
        }
        let saved = match &installation_file {
            Some(path) => tokio::fs::read_to_string(path).await.ok(),
            None => None,
        };
        properties.installation_id = saved.filter(|id| !id.is_empty());
        if properties.installation_id.is_none() {
            properties.installation_id = within(
                experiments(&app, &transport, &properties),
                "installation ID",
            )
            .await
            .and_then(|experiments| experiments.installation);
            if let (Some(path), Some(id)) = (installation_file, properties.installation_id.clone())
            {
                let _finished = tokio::task::spawn_blocking(move || {
                    if let Err(error) = private_file::write(&path, &id) {
                        warn!(%error, path = %path.display(), "could not save the installation ID");
                    }
                })
                .await;
            }
        }
        let _ = ready.send(Some(properties));
    });
    Pending(pending)
}

async fn experiments(
    app: &WebApp,
    transport: &Transport,
    properties: &ClientProperties,
) -> Result<http::Experiments, http::Error> {
    let headers = properties.headers(AccountKind::User, &Liveness::default())?;
    app.experiments(transport, headers).await
}

async fn within<T>(
    request: impl Future<Output = Result<T, http::Error>>,
    what: &'static str,
) -> Option<T> {
    match timeout(PATIENCE, request).await {
        Ok(Ok(found)) => Some(found),
        Ok(Err(error)) => {
            warn!(%error, "could not get the {what} from Discord");
            None
        }
        Err(_elapsed) => {
            warn!("timed out getting the {what} from Discord");
            None
        }
    }
}
