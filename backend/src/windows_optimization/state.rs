use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default)]
pub struct WindowsOptimizationState(Arc<AtomicBool>);
pub struct FirmwareRestartGuard {
    state: WindowsOptimizationState,
}
impl Drop for FirmwareRestartGuard {
    fn drop(&mut self) {
        self.state.0.store(false, Ordering::Release);
    }
}
impl WindowsOptimizationState {
    pub fn begin_firmware_restart(&self) -> Result<FirmwareRestartGuard, String> {
        if self
            .0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return Err("Another Windows optimization action is already running.".into());
        }
        Ok(FirmwareRestartGuard {
            state: self.clone(),
        })
    }
    pub fn firmware_restart_active(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_restart_rejects_overlap_and_clears_on_drop() {
        let state = WindowsOptimizationState::default();
        let restart = state.begin_firmware_restart().unwrap();
        assert!(state.firmware_restart_active());
        assert!(state.begin_firmware_restart().is_err());
        drop(restart);
        assert!(!state.firmware_restart_active());
        assert!(state.begin_firmware_restart().is_ok());
    }
}
