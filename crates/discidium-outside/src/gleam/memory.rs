use std::collections::HashSet;
use std::time::SystemTime;

use camino::{Utf8Path, Utf8PathBuf};
use gleam_core::io::memory::InMemoryFileSystem;
use gleam_core::io::{
    BeamCompilerIO, Command, CommandExecutor, CompileUnit, FileSystemReader, FileSystemWriter,
    ReadDir, Stdio, WrappedReader,
};
use gleam_core::{Error, Result};

#[derive(Clone, Debug, Default)]
pub struct Memory {
    files: InMemoryFileSystem,
}

impl CommandExecutor for Memory {
    fn exec(&self, _command: Command) -> Result<i32, Error> {
        Ok(1)
    }
}

impl BeamCompilerIO for Memory {
    fn compile_beam(
        &self,
        _out: &Utf8Path,
        _lib: &Utf8Path,
        _modules: &HashSet<CompileUnit>,
        _stdio: Stdio,
    ) -> Result<(), Error> {
        Ok(())
    }
}

impl FileSystemWriter for Memory {
    fn mkdir(&self, path: &Utf8Path) -> Result<(), Error> {
        self.files.mkdir(path)
    }

    fn write(&self, path: &Utf8Path, content: &str) -> Result<(), Error> {
        self.files.write(path, content)
    }

    fn write_bytes(&self, path: &Utf8Path, content: &[u8]) -> Result<(), Error> {
        self.files.write_bytes(path, content)
    }

    fn delete_directory(&self, path: &Utf8Path) -> Result<(), Error> {
        self.files.delete_directory(path)
    }

    fn copy(&self, _from: &Utf8Path, _to: &Utf8Path) -> Result<(), Error> {
        Ok(())
    }

    fn copy_dir(&self, _from: &Utf8Path, _to: &Utf8Path) -> Result<(), Error> {
        Ok(())
    }

    fn hardlink(&self, _from: &Utf8Path, _to: &Utf8Path) -> Result<(), Error> {
        Ok(())
    }

    fn symlink_dir(&self, _from: &Utf8Path, _to: &Utf8Path) -> Result<(), Error> {
        Ok(())
    }

    fn delete_file(&self, path: &Utf8Path) -> Result<(), Error> {
        self.files.delete_file(path)
    }

    fn exists(&self, path: &Utf8Path) -> bool {
        self.files.exists(path)
    }
}

impl FileSystemReader for Memory {
    fn read_dir(&self, path: &Utf8Path) -> Result<ReadDir> {
        self.files.read_dir(path)
    }

    fn read(&self, path: &Utf8Path) -> Result<String, Error> {
        self.files.read(path)
    }

    fn read_bytes(&self, path: &Utf8Path) -> Result<Vec<u8>, Error> {
        self.files.read_bytes(path)
    }

    fn reader(&self, path: &Utf8Path) -> Result<WrappedReader, Error> {
        self.files.reader(path)
    }

    fn is_file(&self, path: &Utf8Path) -> bool {
        self.files.is_file(path)
    }

    fn is_directory(&self, path: &Utf8Path) -> bool {
        self.files.is_directory(path)
    }

    fn modification_time(&self, path: &Utf8Path) -> Result<SystemTime, Error> {
        self.files.modification_time(path)
    }

    fn canonicalise(&self, path: &Utf8Path) -> Result<Utf8PathBuf, Error> {
        self.files.canonicalise(path)
    }

    fn is_same_file(&self, left: &Utf8Path, right: &Utf8Path) -> Result<bool, Error> {
        Ok(left == right)
    }
}
