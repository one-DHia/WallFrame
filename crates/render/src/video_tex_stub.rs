//! Non-Windows stub for embedded MP4 `.tex` video texture decoding.
//!
//! On macOS, a future AVFoundation (`AVAssetReader`) backend can replace this module while
//! keeping the public API identical.

use crate::GpuContext;
use crate::texture::GpuTexture;

/// Stub video texture player on non-Windows targets.
#[derive(Debug)]
pub struct VideoTexturePlayer;

impl VideoTexturePlayer {
    /// Returns an error indicating native embedded MP4 video texture decoding is not yet
    /// implemented on this platform.
    pub fn from_mp4_bytes(
        _gpu: &GpuContext,
        _mp4_bytes: &[u8],
        _flags_raw: u32,
        _label: &str,
    ) -> Result<(Self, GpuTexture), String> {
        Err(
            "Embedded MP4 video texture decoding is not yet implemented on this platform"
                .to_string(),
        )
    }

    /// Video frame width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        0
    }

    /// Video frame height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        0
    }

    /// No-op on non-Windows targets.
    pub fn request_time(&self, _time_sec: f32) {}

    /// No-op on non-Windows targets.
    pub fn upload_ready(
        &self,
        _gpu: &GpuContext,
        _encoder: &mut wgpu::CommandEncoder,
        _target: &GpuTexture,
    ) {
    }
}
