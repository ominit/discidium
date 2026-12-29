use std::collections::BTreeSet;
use std::num::NonZeroU16;

use davey::{DaveSession, MediaType, ProposalsOperationType};
use discidium_model::UserId;
use tracing::{debug, warn};

use crate::signal::{self, COMMIT_WELCOME, KEY_PACKAGE};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Discord asked to turn end-to-end encryption off")]
    Downgrade,
    #[error("Discord asked for an unknown encryption version {0}")]
    Version(u16),
    #[error("encryption failed: {0}")]
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Text(String),
    Binary(Vec<u8>),
}

pub struct Dave {
    user: UserId,
    group: u64,
    version: u16,
    session: Option<DaveSession>,
    others: BTreeSet<UserId>,
}

fn failed(error: &impl ToString) -> Error {
    Error::Failed(error.to_string())
}

impl Dave {
    pub const fn new(user: UserId, group: u64) -> Self {
        Self {
            user,
            group,
            version: 0,
            session: None,
            others: BTreeSet::new(),
        }
    }

    pub fn join(&mut self, user: UserId) {
        if user != self.user {
            self.others.insert(user);
        }
    }

    pub fn leave(&mut self, user: UserId) {
        self.others.remove(&user);
    }

    pub fn start(&mut self, version: u16) -> Result<Reply, Error> {
        let wanted = NonZeroU16::new(version).ok_or(Error::Downgrade)?;
        if version > signal::DAVE_VERSION {
            return Err(Error::Version(version));
        }
        self.version = version;
        let (user, group) = (self.user.get(), self.group);
        let session = match self.session.take() {
            Some(mut session) => {
                session
                    .reinit(wanted, user, group, None)
                    .map_err(|error| failed(&error))?;
                self.session.insert(session)
            }
            None => self.session.insert(
                DaveSession::new(wanted, user, group, None).map_err(|error| failed(&error))?,
            ),
        };
        let package = session
            .create_key_package()
            .map_err(|error| failed(&error))?;
        Ok(Reply::Binary(signal::binary(KEY_PACKAGE, &package)))
    }

    pub fn external_sender(&mut self, sender: &[u8]) -> Result<(), Error> {
        self.session
            .as_mut()
            .map_or(Ok(()), |session| session.set_external_sender(sender))
            .map_err(|error| failed(&error))
    }

    pub fn proposals(&mut self, payload: &[u8]) -> Result<Option<Reply>, Error> {
        let (Some(session), Some((kind, proposals))) =
            (self.session.as_mut(), payload.split_first())
        else {
            return Ok(None);
        };
        let kind = if *kind == 0 {
            ProposalsOperationType::APPEND
        } else {
            ProposalsOperationType::REVOKE
        };
        let expected = Self::expected(self.user, &self.others);
        let answer = session
            .process_proposals(kind, proposals, Some(&expected))
            .map_err(|error| failed(&error))?;
        Ok(answer.map(|answer| {
            let mut message = answer.commit;
            message.extend(answer.welcome.unwrap_or_default());
            Reply::Binary(signal::binary(COMMIT_WELCOME, &message))
        }))
    }

    fn expected(user: UserId, others: &BTreeSet<UserId>) -> Vec<u64> {
        std::iter::once(user)
            .chain(others.iter().copied())
            .map(UserId::get)
            .collect()
    }

    pub fn commit(&mut self, transition: u16, message: &[u8]) -> Result<Vec<Reply>, Error> {
        let Some(session) = self.session.as_mut() else {
            return Ok(Vec::new());
        };
        match session.process_commit(message) {
            Ok(false) => Ok(Vec::new()),
            Ok(true) => self.prepared(transition),
            Err(error) => {
                warn!(%error, transition, "could not process an encryption commit");
                self.recover(transition)
            }
        }
    }

    pub fn welcome(&mut self, transition: u16, message: &[u8]) -> Result<Vec<Reply>, Error> {
        let expected = Self::expected(self.user, &self.others);
        let Some(session) = self.session.as_mut() else {
            return Ok(Vec::new());
        };
        match session.process_welcome(message, Some(&expected)) {
            Ok(()) => self.prepared(transition),
            Err(error) => {
                warn!(%error, transition, "could not process an encryption welcome");
                self.recover(transition)
            }
        }
    }

    fn recover(&mut self, transition: u16) -> Result<Vec<Reply>, Error> {
        let package = self.start(self.version)?;
        Ok(vec![
            Reply::Text(signal::invalid_commit(transition)),
            package,
        ])
    }

    fn prepared(&mut self, transition: u16) -> Result<Vec<Reply>, Error> {
        let version = self.version;
        self.prepare(transition, version)
            .map(|reply| reply.into_iter().collect())
    }

    pub fn prepare(&mut self, transition: u16, version: u16) -> Result<Option<Reply>, Error> {
        if version == 0 {
            return Err(Error::Downgrade);
        }
        if let Some(session) = self.session.as_mut() {
            session
                .prepare_transition(transition, version)
                .map_err(|error| failed(&error))?;
        }
        Ok((transition != 0).then(|| Reply::Text(signal::ready_for_transition(transition))))
    }

    pub fn execute(&mut self, transition: u16) -> Result<(), Error> {
        if let Some(session) = self.session.as_mut() {
            session
                .execute_transition(transition)
                .map_err(|error| failed(&error))?;
        }
        Ok(())
    }

    pub fn privacy_code(&self) -> Option<String> {
        self.session
            .as_ref()?
            .voice_privacy_code()
            .map(str::to_owned)
    }

    pub fn is_ready(&self) -> bool {
        self.session.as_ref().is_some_and(DaveSession::is_ready)
    }

    pub fn encrypt(&mut self, opus: &[u8]) -> Option<Vec<u8>> {
        let session = self
            .session
            .as_mut()
            .filter(|session| session.can_encrypt())?;
        session
            .encrypt_opus(opus)
            .map(std::borrow::Cow::into_owned)
            .inspect_err(|error| debug!(%error, "outgoing audio not encrypted"))
            .ok()
    }

    pub fn encrypt_video(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let session = self
            .session
            .as_mut()
            .filter(|session| session.can_encrypt())?;
        session
            .encrypt(MediaType::VIDEO, davey::Codec::VP8, frame)
            .map(std::borrow::Cow::into_owned)
            .inspect_err(|error| debug!(%error, "outgoing video not encrypted"))
            .ok()
    }

    pub fn decrypt(&mut self, user: UserId, frame: &[u8]) -> Option<Vec<u8>> {
        self.session
            .as_mut()?
            .decrypt(user.get(), MediaType::AUDIO, frame)
            .inspect_err(|error| debug!(%error, %user, "incoming audio not decrypted"))
            .ok()
    }

    pub fn decrypt_video(&mut self, user: UserId, frame: &[u8]) -> Option<Vec<u8>> {
        self.session
            .as_mut()?
            .decrypt(user.get(), MediaType::VIDEO, frame)
            .inspect_err(|error| debug!(%error, %user, "incoming video not decrypted"))
            .ok()
    }
}
