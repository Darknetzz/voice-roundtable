//! What stands in for the sound devices in a build without `voice`: there are none.

use super::{Audio, Device, Speaker};
use anyhow::{Result, bail};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::mpsc::Sender;

/// Never made.
pub enum Player {}

/// Never made.
pub enum Recording {}

impl Player {
    pub fn open(_volume: Arc<AtomicU32>, _level: Arc<AtomicU32>) -> Result<Player> {
        bail!("this build has no sound")
    }
}

impl Speaker for Player {
    fn play(&self, _: &Audio) {
        match *self {}
    }

    fn stop(&self) {
        match *self {}
    }

    fn idle(&self) -> bool {
        match *self {}
    }
}

impl Device for Player {
    fn lost(&self) -> bool {
        match *self {}
    }

    fn rest(&self) -> Audio {
        match *self {}
    }
}

pub fn has_mic() -> bool {
    false
}

pub fn open_mic(_samples: Sender<Vec<f32>>, _lost: Arc<AtomicBool>) -> Result<Recording> {
    bail!("this build has no microphone")
}
