use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel, sync_channel};
use std::thread;
use std::time::Duration;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use super::trees::{Parents, roots};
use super::{App, Process, ProcessMode, Track, list_processes};

fn parents() -> Result<Parents, String> {
    let mut system = System::new().map_err(|e| e.to_string())?;
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let parents: Parents = system
        .processes()
        .iter()
        .map(|(pid, process)| (pid.as_u32(), process.parent().map_or(0, |p| p.as_u32())))
        .collect();
    if !parents.contains_key(&std::process::id()) {
        return Err("Couldn't identify Discidium's audio.".into());
    }
    Ok(parents)
}

pub(super) fn included(apps: &[App]) -> Result<BTreeSet<u32>, String> {
    let parents = parents()?;
    let blocked = BTreeSet::from([std::process::id()]);
    let allowed = roots(apps.iter().map(|app| app.pid), &blocked, &parents);
    if allowed.is_empty() || apps.iter().any(|app| !parents.contains_key(&app.pid)) {
        return Err("Can't capture the selected app. Choose another audio source.".into());
    }
    Ok(allowed)
}

struct Change {
    keep: BTreeSet<u32>,
    add: Vec<(u32, Track)>,
}

fn refresh(excluded: &[App], current: &BTreeSet<u32>) -> Result<Change, String> {
    let sessions = list_processes().map_err(|error| error.to_string())?;
    let parents = parents()?;
    let mut blocked = BTreeSet::from([std::process::id()]);
    blocked.extend(excluded.iter().map(|app| app.pid));
    for session in &sessions {
        if excluded
            .iter()
            .any(|app| app.name.eq_ignore_ascii_case(&session.name))
        {
            blocked.insert(session.pid);
        }
    }
    let active = sessions
        .iter()
        .filter(|app| app.is_output_active != Some(false) && parents.contains_key(&app.pid))
        .map(|app| app.pid);
    let mut keep = roots(active, &blocked, &parents);
    let mut add = Vec::new();
    for &pid in keep.difference(current) {
        if let Ok(track) = Track::open(Process::new(pid, ProcessMode::Include)) {
            add.push((pid, track));
        }
    }
    keep.retain(|pid| current.contains(pid) || add.iter().any(|(added, _)| added == pid));
    Ok(Change { keep, add })
}

pub(super) struct Watch {
    updates: Receiver<Result<Change, String>>,
    stop: Sender<()>,
}

impl Watch {
    pub(super) fn start(excluded: Vec<App>) -> Result<Self, String> {
        let (send, updates) = sync_channel(1);
        let (stop, stopped) = channel();
        thread::Builder::new()
            .name("stream-apps".into())
            .spawn(move || {
                let mut current = BTreeSet::new();
                loop {
                    let change = match refresh(&excluded, &current) {
                        Ok(change) => change,
                        Err(error) => {
                            let _ = send.send(Err(error));
                            break;
                        }
                    };
                    if change.keep != current {
                        current.clone_from(&change.keep);
                        if send.send(Ok(change)).is_err() {
                            break;
                        }
                    }
                    if stopped.recv_timeout(Duration::from_secs(1))
                        != Err(RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { updates, stop })
    }

    pub(super) fn update(&self, tracks: &mut Vec<(u32, Track)>) -> Result<(), String> {
        loop {
            match self.updates.try_recv() {
                Ok(change) => {
                    let change = change?;
                    tracks.retain(|(id, _)| change.keep.contains(id));
                    tracks.extend(change.add);
                }
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err("App audio capture stopped.".into()),
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}
