use std::io;
use std::path::Path;

use rune_update::win_install::{SetupMeta, append_overlay, read_overlay_from_bytes};

pub struct Archive<'a> {
    pub payload: &'a [u8],
    meta: SetupMeta,
}

impl<'a> Archive<'a> {
    pub fn read(setup: &'a [u8]) -> io::Result<Self> {
        let info = read_overlay_from_bytes(setup)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("Missing setup archive"))?;
        let footer = info.footer;
        let start = usize::try_from(footer.payload_offset).map_err(io::Error::other)?;
        let end = usize::try_from(footer.payload_offset + footer.payload_len)
            .map_err(io::Error::other)?;
        let payload = setup
            .get(start..end)
            .ok_or_else(|| io::Error::other("Incomplete setup archive"))?;
        Ok(Self {
            payload,
            meta: info.meta,
        })
    }

    pub fn with_launcher(&self, launcher: &Path) -> io::Result<Vec<u8>> {
        let mut exe = std::fs::read(launcher)?;
        append_overlay(&mut exe, self.payload, &self.meta).map_err(io::Error::other)?;
        Ok(exe)
    }
}
