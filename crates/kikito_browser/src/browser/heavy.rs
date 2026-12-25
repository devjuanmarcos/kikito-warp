//! Keeps the agents of this computer from loading and capturing too many pages at once.
//!
//! Each agent has a server of its own, so the places are files that a server locks while it works.
//! Windows releases the lock of a server that dies.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use super::broker::{SPARE_MEMORY, free_memory};

/// Work goes on without a place after this long: pages that never finish loading must not stop
/// every agent.
const PATIENCE: Duration = Duration::from_secs(15);
const PLACES_SHORT_OF_MEMORY: usize = 2;

fn folder() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("warp").join("KikitoVagas"))
}

fn places() -> usize {
    if free_memory() < SPARE_MEMORY {
        return PLACES_SHORT_OF_MEMORY;
    }
    thread::available_parallelism().map_or(4, |cores| (cores.get() / 2).clamp(4, 8))
}

/// Waits for a place among those of every agent, which lasts as long as the file is held. `None`
/// when none was free in time.
pub(super) fn place() -> Option<File> {
    wait(&folder()?, places, PATIENCE)
}

fn wait(folder: &Path, places: impl Fn() -> usize, patience: Duration) -> Option<File> {
    fs::create_dir_all(folder).ok()?;
    let deadline = Instant::now() + patience;
    loop {
        for index in 0..places() {
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(folder.join(index.to_string()))
                .ok()?;
            if file.try_lock().is_ok() {
                return Some(file);
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
#[path = "heavy_tests.rs"]
mod tests;
