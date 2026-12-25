use std::path::Path;
use std::process::Command;

use crate::{Exit, Status, Wake};

pub enum Updates {}

impl Updates {
    pub fn start(_data_dir: &Path, _wake: Wake) -> Option<Self> {
        None
    }

    pub const fn status(&self) -> Status {
        match *self {}
    }

    pub const fn next_version(&self) -> Option<Command> {
        match *self {}
    }

    pub const fn poll(&mut self) -> Option<Exit> {
        match *self {}
    }

    pub const fn install(&mut self) {
        match *self {}
    }

    pub const fn focus(&mut self, _focused: bool) {
        match *self {}
    }

    pub const fn quitting(&mut self) {
        match *self {}
    }

    pub const fn finish_quitting(&mut self) {
        match *self {}
    }
}
