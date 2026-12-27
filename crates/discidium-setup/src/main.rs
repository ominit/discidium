#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::Path;
use std::process::{Command, ExitCode};
use std::{env, fs, io};

use discidium_setup::Archive;
use rune_update::dialog::{self, Kind};
use rune_update::win_install::extract_archive_bytes;

fn unpack(dir: &Path, app: &Path) -> io::Result<()> {
    let setup = fs::read(env::current_exe()?)?;
    let archive = Archive::read(&setup)?;
    extract_archive_bytes(archive.payload, dir).map_err(io::Error::other)?;
    fs::write(app, archive.with_launcher(app)?)
}

fn run() -> io::Result<ExitCode> {
    let dir = tempfile::tempdir()?;
    let app = dir.path().join("discidium.exe");
    unpack(dir.path(), &app)?;
    let status = Command::new(app).args(env::args_os().skip(1)).status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> io::Result<ExitCode> {
    run().inspect_err(|error| {
        if !env::args_os().any(|arg| arg == "--quiet") {
            dialog::alert(
                Kind::Error,
                "Couldn't start the Discidium installer",
                &error.to_string(),
            );
        }
    })
}
