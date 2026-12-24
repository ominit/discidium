use std::error::Error;
use std::io::Read;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use jiff::Timestamp;
use rune_update::model::UpdateError;
use rune_update::transport::{HttpRequest, Transport};
use rune_update::trust::{SignatureVerifier, SigningKeySet, VerificationKey};
use sigstore_tuf::transport::FetchFuture;
use sigstore_tuf::{Repository, Updater};
use sigstore_verify::trust_root::{SigstoreInstance, TrustedRoot};
use sigstore_verify::types::{Artifact, Bundle};
use sigstore_verify::{VerificationPolicy, verify};
use tracing::warn;

const RELEASES: &str = "1480996985@refs/heads/main";
const GITHUB_ACTIONS: &str = "https://token.actions.githubusercontent.com";
const SIGSTORE: &str = "https://tuf-repo-cdn.sigstore.dev";
const SIGSTORE_FOR_WINDOWS_10: &str = "https://sigstore.github.io/root-signing";
const SIGSTORE_ROOT: &[u8] = include_bytes!("../assets/sigstore-root.json");
const PATIENCE: Duration = Duration::from_secs(20);

pub fn releases() -> SigningKeySet {
    SigningKeySet::from_keys([VerificationKey::new(RELEASES)])
}

pub struct GitHubBuild {
    trusted: Mutex<Arc<TrustedRoot>>,
    transport: Arc<dyn Transport>,
    now: fn() -> Timestamp,
}

impl GitHubBuild {
    pub fn new(transport: Arc<dyn Transport>) -> Result<Self, UpdateError> {
        let trusted = SigstoreInstance::PublicGood
            .embedded_trusted_root()
            .map_err(|error| refused(&error))?;
        Ok(Self {
            trusted: Mutex::new(Arc::new(trusted)),
            transport,
            now: Timestamp::now,
        })
    }

    fn check(
        &self,
        allowed: &[VerificationKey],
        update: &Artifact<'_>,
        signature: &str,
    ) -> Result<(), UpdateError> {
        let bundle = Bundle::from_json(signature).map_err(|error| refused(&error))?;
        let builder = self.builder(update, &bundle)?;
        if allowed.iter().any(|key| key.bytes() == builder.as_bytes()) {
            Ok(())
        } else {
            Err(UpdateError::verification(format!(
                "the update was built by {builder}"
            )))
        }
    }

    fn builder(&self, update: &Artifact<'_>, bundle: &Bundle) -> Result<String, UpdateError> {
        let trusted = Arc::clone(&self.trusted.lock().unwrap_or_else(PoisonError::into_inner));
        let error = match builder(update, bundle, &trusted) {
            Ok(builder) => return Ok(builder),
            Err(error) => error,
        };
        let latest = self.latest_trusted().map_err(|problem| {
            warn!(problem = %chain(&problem), "could not get Sigstore's latest keys");
            refused(&error)
        })?;
        let builder = builder(update, bundle, &latest).map_err(|error| refused(&error))?;
        *self.trusted.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(latest);
        Ok(builder)
    }

    fn latest_trusted(&self) -> Result<TrustedRoot, sigstore_tuf::Error> {
        self.trusted_from(SIGSTORE)
            .or_else(|_| self.trusted_from(SIGSTORE_FOR_WINDOWS_10))
    }

    fn trusted_from(&self, site: &'static str) -> Result<TrustedRoot, sigstore_tuf::Error> {
        let now = (self.now)();
        let transport = Arc::clone(&self.transport);
        let mut updater = Updater::new(Sigstore { site, transport }, SIGSTORE_ROOT)?;
        let latest = async {
            updater.refresh(now).await?;
            updater.get_target("trusted_root.json", now).await
        }
        .now_or_never()
        .ok_or_else(|| sigstore_tuf::Error::transport("the answer never came"))??;
        serde_json::from_slice(&latest).map_err(sigstore_tuf::Error::from)
    }
}

impl SignatureVerifier for GitHubBuild {
    fn verify(
        &self,
        allowed: &[VerificationKey],
        update: &[u8],
        signature: &str,
    ) -> Result<(), UpdateError> {
        self.check(allowed, &Artifact::from(update), signature)
    }
}

fn builder(
    update: &Artifact<'_>,
    bundle: &Bundle,
    trusted: &TrustedRoot,
) -> Result<String, sigstore_verify::Error> {
    let policy = VerificationPolicy::any_identity().require_issuer(GITHUB_ACTIONS);
    let signed = verify(update.clone(), bundle, &policy, trusted)?;
    let claims = signed
        .certificate()
        .map(|certificate| &certificate.ci_claims);
    let repository = claims.and_then(|claims| claims.source_repository_identifier.as_deref());
    let branch = claims.and_then(|claims| claims.source_repository_ref.as_deref());
    Ok(format!(
        "{}@{}",
        repository.unwrap_or_default(),
        branch.unwrap_or_default()
    ))
}

fn refused(error: &(dyn Error + 'static)) -> UpdateError {
    UpdateError::verification(format!("the signature was refused: {}", chain(error)))
}

fn chain(error: &(dyn Error + 'static)) -> String {
    std::iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

struct Sigstore {
    site: &'static str,
    transport: Arc<dyn Transport>,
}

impl Sigstore {
    fn get(&self, path: &str, limit: u64) -> sigstore_tuf::Result<Option<Vec<u8>>> {
        let url = format!("{}/{path}", self.site);
        let response = self
            .transport
            .get(&HttpRequest {
                url: url.clone(),
                headers: Vec::new(),
                timeout: Some(PATIENCE),
            })
            .map_err(|error| sigstore_tuf::Error::transport_with_source(url.clone(), error))?;
        match response.status {
            200 => {}
            403 | 404 => return Ok(None),
            status => {
                return Err(sigstore_tuf::Error::transport(format!(
                    "{url} answered {status}"
                )));
            }
        }
        let mut body = Vec::new();
        response
            .body
            .take(limit.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|error| sigstore_tuf::Error::transport_with_source(url.clone(), error))?;
        if u64::try_from(body.len()).is_ok_and(|length| length <= limit) {
            Ok(Some(body))
        } else {
            Err(sigstore_tuf::Error::transport(format!(
                "{url} is larger than {limit} bytes"
            )))
        }
    }
}

impl Repository for Sigstore {
    fn fetch_metadata<'a>(&'a self, name: &'a str, limit: u64) -> FetchFuture<'a> {
        Box::pin(async move { self.get(name, limit) })
    }

    fn fetch_target<'a>(&'a self, path: &'a str, limit: u64) -> FetchFuture<'a> {
        Box::pin(async move { self.get(&format!("targets/{path}"), limit) })
    }
}

#[cfg(test)]
mod tests;
