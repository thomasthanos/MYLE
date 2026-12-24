use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default)]
pub struct FirmwareRestartState(Arc<AtomicBool>);
pub struct FirmwareRestartGuard {
    state: FirmwareRestartState,
}
impl Drop for FirmwareRestartGuard {
    fn drop(&mut self) {
        self.state.0.store(false, Ordering::Release);
    }
}
impl FirmwareRestartState {
    pub fn begin(&self) -> Result<FirmwareRestartGuard, String> {
        if self
            .0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return Err("A restart to BIOS / UEFI is already being requested.".into());
        }
        Ok(FirmwareRestartGuard {
            state: self.clone(),
        })
    }
    pub fn active(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_restart_rejects_overlap_and_clears_on_drop() {
        let state = FirmwareRestartState::default();
        let restart = state.begin().unwrap();
        assert!(state.active());
        assert!(state.begin().is_err());
        drop(restart);
        assert!(!state.active());
        assert!(state.begin().is_ok());
    }
}
