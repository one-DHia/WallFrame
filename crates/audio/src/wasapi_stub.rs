//! Non-Windows stub for loopback audio capture and other-app audio monitoring.
//!
//! On macOS, a future ScreenCaptureKit backend can replace this module while keeping the
//! public API identical.

use crate::fft::AudioSpectrumSnapshot;

/// Placeholder loopback audio capture returning silent FFT snapshots on non-Windows targets.
#[derive(Debug, Default)]
pub struct WasapiLoopbackCapture {
    paused: bool,
}

impl WasapiLoopbackCapture {
    /// Starts the capture stub (no-op on non-Windows targets).
    #[must_use]
    pub fn start() -> Self {
        Self::default()
    }

    /// Sets the paused state.
    pub fn set_paused(&self, _paused: bool) {}

    /// Returns a silent audio spectrum snapshot.
    #[must_use]
    pub fn snapshot(&self) -> AudioSpectrumSnapshot {
        let _ = self.paused;
        AudioSpectrumSnapshot::default()
    }

    /// Stops the capture stub (no-op on non-Windows targets).
    pub fn stop(&mut self) {}
}

/// Placeholder other-app audio monitor on non-Windows targets.
#[derive(Debug, Default)]
pub struct OtherAudioMonitor;

impl OtherAudioMonitor {
    /// Starts the monitor stub (no-op on non-Windows targets).
    #[must_use]
    pub fn start() -> Self {
        Self
    }

    /// Always returns `false` on non-Windows targets.
    #[must_use]
    pub fn is_other_app_playing(&self) -> bool {
        false
    }

    /// Stops the monitor stub (no-op on non-Windows targets).
    pub fn stop(&mut self) {}
}
