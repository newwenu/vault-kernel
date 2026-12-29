use crate::types::sync::{Readyness, SyncError};

use super::SyncEngine;

impl SyncEngine {
    pub fn readyness(&self) -> Result<Readyness, SyncError> {
        self.git_sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .readyness()
            .map_err(SyncError::from)
    }

    pub fn prepare(&self) -> Result<(), SyncError> {
        self.git_sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prepare()
            .map_err(SyncError::from)
    }

    pub fn finalize(&self, msg: &str) -> Result<(), SyncError> {
        self.git_sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finalize(msg, false)
            .map_err(SyncError::from)
    }

    pub fn finalize_force(&self, msg: &str) -> Result<(), SyncError> {
        self.git_sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finalize(msg, true)
            .map_err(SyncError::from)
    }
}
