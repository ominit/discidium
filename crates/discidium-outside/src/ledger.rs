use std::fs::File;
use std::io;
use std::path::Path;

use tempfile::TempPath;

const BUSY: u8 = 1;

pub struct Ledger(TempPath);

impl Ledger {
    pub fn new() -> io::Result<Self> {
        Ok(Self(tempfile::NamedTempFile::new()?.into_temp_path()))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn busy(&self) -> Vec<u32> {
        let marks = std::fs::read(&self.0).unwrap_or_default();
        (0..)
            .zip(marks)
            .filter_map(|(plugin, mark)| (mark == BUSY).then_some(plugin))
            .collect()
    }
}

pub struct Mark {
    file: Option<File>,
    plugin: u32,
}

impl Mark {
    pub fn new(path: &Path, plugin: u32) -> Self {
        Self {
            file: File::options().write(true).open(path).ok(),
            plugin,
        }
    }

    pub fn set(&self, busy: bool) {
        if let Some(file) = &self.file {
            let _ = write_at(file, &[u8::from(busy)], self.plugin.into());
        }
    }
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, bytes, at)
}

#[cfg(windows)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, bytes, at)
}
