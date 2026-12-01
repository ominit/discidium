mod fake;
mod record;

pub use fake::{FakeDiscord, ReceivedRequest};
pub use record::{Entry, LoadError, Recorder, Recording, redact};
