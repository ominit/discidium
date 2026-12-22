use flate2::{Decompress, FlushDecompress, Status};

const SUFFIX: [u8; 4] = [0x00, 0x00, 0xff, 0xff];

#[derive(Debug, thiserror::Error)]
pub enum InflateError {
    #[error("corrupt zlib stream: {0}")]
    Zlib(#[from] flate2::DecompressError),
    #[error("inflated payload is not UTF-8")]
    Utf8(#[from] std::string::FromUtf8Error),
}

pub struct Inflater {
    decompress: Decompress,
    pending: Vec<u8>,
}

impl Default for Inflater {
    fn default() -> Self {
        Self {
            decompress: Decompress::new(true),
            pending: Vec::new(),
        }
    }
}

impl Inflater {
    pub fn push(&mut self, frame: &[u8]) -> Result<Option<String>, InflateError> {
        self.pending.extend_from_slice(frame);
        if !self.pending.ends_with(&SUFFIX) {
            return Ok(None);
        }
        let input = std::mem::take(&mut self.pending);
        let mut output = Vec::with_capacity(input.len().saturating_mul(4));
        let mut consumed = 0;
        loop {
            if output.len() == output.capacity() {
                output.reserve(output.capacity().max(1024));
            }
            let before_in = self.decompress.total_in();
            let remaining = input.get(consumed..).unwrap_or_default();
            let status =
                self.decompress
                    .decompress_vec(remaining, &mut output, FlushDecompress::Sync)?;
            let read =
                usize::try_from(self.decompress.total_in() - before_in).unwrap_or(usize::MAX);
            consumed = consumed.saturating_add(read);
            let input_done = consumed >= input.len();
            let output_full = output.len() == output.capacity();
            match status {
                Status::StreamEnd => break,
                Status::Ok | Status::BufError if input_done && !output_full => break,
                Status::Ok | Status::BufError => {}
            }
        }
        Ok(Some(String::from_utf8(output)?))
    }
}

#[cfg(test)]
mod tests;
