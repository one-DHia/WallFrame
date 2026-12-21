//! Non-Windows stub implementation for `frame-desktop-host`.
//!
//! Provides the full public data-type and API surface so cross-platform crates and the
//! `frame-tools` CLI (`render-scene`, `render-live2d`, `shader-audit`, `pkg-extract`,
//! `tex-to-png`, `scene-dump`, `compare`, `list-library`, `show-config`, `test-web-shim`)
//! compile and run cleanly on macOS/Linux.
//!
//! Desktop wallpaper window embedding behind macOS Finder icons (AppKit `NSWindow` at
//! `kCGDesktopWindowLevel`) is tracked as Phase 2 of the macOS port.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

/// Errors returned by desktop host operations.
#[derive(Debug)]
pub enum DesktopHostError {
    /// Operation is not yet implemented on this platform.
    UnsupportedPlatform(&'static str),
    /// Explorer's `Progman` window could not be located.
    ProgmanNotFound,
    /// Neither Windows 11 24H2 Raised Desktop nor classic `WorkerW` could be located.
    DesktopTargetNotFound,
    /// No active display monitors were enumerated.
    NoMonitorsFound,
    /// A window handle was invalid or null when a non-null handle was required.
    InvalidWindowHandle(&'static str),
    /// Launching or embedding an external application wallpaper failed.
    AppEmbed(String),
}

impl fmt::Display for DesktopHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform(op) => {
                write!(f, "`{op}` is not yet implemented on this platform")
            }
            Self::ProgmanNotFound => write!(f, "Explorer `Progman` window not found"),
            Self::DesktopTargetNotFound => {
                write!(
                    f,
                    "Failed to locate desktop embedding target (Progman/WorkerW)"
                )
            }
            Self::NoMonitorsFound => write!(f, "No active display monitors found"),
            Self::InvalidWindowHandle(ctx) => write!(f, "Invalid window handle: {ctx}"),
            Self::AppEmbed(msg) => write!(f, "Application wallpaper error: {msg}"),
        }
    }
}

impl std::error::Error for DesktopHostError {}

/// Convenience result alias for `frame-desktop-host`.
pub type Result<T> = std::result::Result<T, DesktopHostError>;

/// Standard reference DPI (`96`).
pub const DEFAULT_DPI: u32 = 96;

/// Pixel rectangle in virtual desktop or parent-local coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    /// Left X coordinate (inclusive).
    pub left: i32,
    /// Top Y coordinate (inclusive).
    pub top: i32,
    /// Right X coordinate (exclusive).
    pub right: i32,
    /// Bottom Y coordinate (exclusive).
    pub bottom: i32,
}

impl PixelRect {
    /// Creates a new rectangle from edge coordinates.
    #[must_use]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Rectangle width in pixels (clamped to `>= 0`).
    #[must_use]
    pub const fn width(&self) -> u32 {
        let w = self.right - self.left;
        if w > 0 { w as u32 } else { 0 }
    }

    /// Rectangle height in pixels (clamped to `>= 0`).
    #[must_use]
    pub const fn height(&self) -> u32 {
        let h = self.bottom - self.top;
        if h > 0 { h as u32 } else { 0 }
    }

    /// Returns `true` if `(x, y)` lies inside this rectangle.
    #[must_use]
    pub const fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// Translates this rectangle relative to `(origin_x, origin_y)`.
    #[must_use]
    pub const fn relative_to_origin(&self, origin_x: i32, origin_y: i32) -> Self {
        Self {
            left: self.left - origin_x,
            top: self.top - origin_y,
            right: self.right - origin_x,
            bottom: self.bottom - origin_y,
        }
    }

    /// Returns `true` if `other` covers `self` within `tolerance_px`.
    #[must_use]
    pub fn is_covered_by(&self, other: Self, tolerance_px: i32) -> bool {
        other.left <= self.left + tolerance_px
            && other.top <= self.top + tolerance_px
            && other.right >= self.right - tolerance_px
            && other.bottom >= self.bottom - tolerance_px
    }
}

/// Active display monitor metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// OS display identifier.
    pub device_name: String,
    /// Opaque platform monitor handle.
    pub handle: isize,
    /// Full bounds in virtual screen pixels.
    pub bounds: PixelRect,
    /// Work area excluding docks/taskbars.
    pub work_area: PixelRect,
    /// Horizontal DPI.
    pub dpi_x: u32,
    /// Vertical DPI.
    pub dpi_y: u32,
    /// Whether this is the primary monitor.
    pub is_primary: bool,
}

impl MonitorInfo {
    /// Effective UI scale factor relative to `DEFAULT_DPI`.
    #[must_use]
    pub fn scale_factor(&self) -> f32 {
        (self.dpi_x as f32 / DEFAULT_DPI as f32).max(0.5)
    }
}

/// Diff between two monitor topology snapshots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonitorTopologyDiff {
    /// Newly connected monitors.
    pub added: Vec<MonitorInfo>,
    /// Monitors whose geometry or DPI changed.
    pub updated: Vec<MonitorInfo>,
    /// Device names of disconnected monitors.
    pub removed: Vec<String>,
}

impl MonitorTopologyDiff {
    /// Computes the diff from `previous` to `current`.
    #[must_use]
    pub fn compute(previous: &[MonitorInfo], current: &[MonitorInfo]) -> Self {
        let mut diff = Self::default();
        for cur in current {
            match previous.iter().find(|p| p.device_name == cur.device_name) {
                None => diff.added.push(cur.clone()),
                Some(prev) if prev != cur => diff.updated.push(cur.clone()),
                Some(_) => {}
            }
        }
        for prev in previous {
            if !current.iter().any(|c| c.device_name == prev.device_name) {
                diff.removed.push(prev.device_name.clone());
            }
        }
        diff
    }

    /// Returns `true` if no monitors were added, updated, or removed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }
}

/// No-op on non-Windows targets.
#[must_use]
pub fn enable_per_monitor_dpi_awareness() -> bool {
    false
}

/// Returns an empty list on non-Windows targets until AppKit screen enumeration is implemented.
pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>> {
    Err(DesktopHostError::UnsupportedPlatform("enumerate_monitors"))
}

/// Maps a screen-space rectangle relative to a parent origin.
#[must_use]
pub fn map_screen_rect_to_parent(rect: PixelRect, parent_origin: (i32, i32)) -> PixelRect {
    rect.relative_to_origin(parent_origin.0, parent_origin.1)
}

/// Controls whether a fullscreen window pauses only its own monitor or all monitors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenPauseScope {
    /// Pause only the monitor covered by the fullscreen app.
    PerMonitor,
    /// Pause every monitor whenever any display has a fullscreen app.
    AllMonitors,
}

/// Per-application foreground override behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRuleBehavior {
    /// Pause rendering while this app is in the foreground.
    Pause,
    /// Keep rendering active even when maximized or fullscreen.
    KeepRunning,
    /// Keep rendering active but mute wallpaper audio.
    Mute,
}

/// Per-application foreground rule matched case-insensitively against the executable basename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPauseRule {
    /// Lowercase executable basename.
    pub exe_name: String,
    /// Behavior applied when this application is in the foreground.
    pub behavior: AppRuleBehavior,
}

/// Configuration for automatic rendering pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PausePolicy {
    /// Pause when a fullscreen app covers the monitor(s).
    pub pause_on_fullscreen: bool,
    /// Pause when any normal application window is maximized.
    pub pause_on_maximized: bool,
    /// Fullscreen / maximized pause scope.
    pub fullscreen_scope: FullscreenPauseScope,
    /// Pause rendering when battery saver is active.
    pub pause_on_battery_saver: bool,
    /// Pause rendering when running on battery power.
    pub pause_on_battery: bool,
    /// Pause rendering when the session is locked.
    pub pause_on_session_lock: bool,
    /// Pixel tolerance for borderless fullscreen detection.
    pub fullscreen_tolerance_px: i32,
    /// Optional per-application overrides.
    pub app_rules: Vec<AppPauseRule>,
}

impl Default for PausePolicy {
    fn default() -> Self {
        Self {
            pause_on_fullscreen: true,
            pause_on_maximized: true,
            fullscreen_scope: FullscreenPauseScope::PerMonitor,
            pause_on_battery_saver: true,
            pause_on_battery: false,
            pause_on_session_lock: true,
            fullscreen_tolerance_px: 2,
            app_rules: Vec::new(),
        }
    }
}

impl PausePolicy {
    /// Disables all automatic pause triggers.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            pause_on_fullscreen: false,
            pause_on_maximized: false,
            fullscreen_scope: FullscreenPauseScope::PerMonitor,
            pause_on_battery_saver: false,
            pause_on_battery: false,
            pause_on_session_lock: false,
            fullscreen_tolerance_px: 2,
            app_rules: Vec::new(),
        }
    }
}

/// Reason a monitor is currently paused (or active).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseReason {
    /// Not paused; actively rendering.
    Active,
    /// User session is locked.
    SessionLocked,
    /// Battery saver is enabled.
    BatterySaver,
    /// Running on battery power.
    OnBattery,
    /// Per-app rule requested pause.
    AppRulePause,
    /// Exclusive fullscreen app detected.
    ExclusiveFullscreen,
    /// Borderless fullscreen window covers the monitor.
    BorderlessFullscreen,
    /// Maximized window covers the monitor.
    MaximizedWindow,
}

impl PauseReason {
    /// Returns `true` if rendering should be paused.
    #[must_use]
    pub const fn is_paused(self) -> bool {
        !matches!(self, Self::Active)
    }
}

/// Snapshot of system pause signals.
#[derive(Debug, Clone, Default)]
pub struct PauseSignals {
    /// Whether the session is locked.
    pub session_locked: bool,
    /// Whether battery saver is active.
    pub battery_saver_active: bool,
    /// Whether running on battery power.
    pub on_battery_power: bool,
    /// Whether an exclusive fullscreen app is active.
    pub exclusive_fullscreen: bool,
    /// Optional foreground window handle and bounds.
    pub foreground_window: Option<(isize, PixelRect)>,
    /// Optional foreground executable basename.
    pub foreground_exe: Option<String>,
    /// Monitor handles with maximized windows.
    pub maximized_monitors: Vec<isize>,
}

/// Returns `true` if a per-app rule requests muting wallpaper audio.
#[must_use]
pub fn evaluate_app_rule_mute(signals: &PauseSignals, policy: &PausePolicy) -> bool {
    let Some(exe) = signals.foreground_exe.as_deref() else {
        return false;
    };
    policy
        .app_rules
        .iter()
        .any(|r| r.behavior == AppRuleBehavior::Mute && r.exe_name.eq_ignore_ascii_case(exe))
}

/// Evaluates pause reasons for each monitor.
#[must_use]
pub fn evaluate_pause_states(
    monitors: &[MonitorInfo],
    signals: &PauseSignals,
    policy: &PausePolicy,
) -> HashMap<String, PauseReason> {
    let global = if policy.pause_on_session_lock && signals.session_locked {
        Some(PauseReason::SessionLocked)
    } else if policy.pause_on_battery_saver && signals.battery_saver_active {
        Some(PauseReason::BatterySaver)
    } else if policy.pause_on_battery && signals.on_battery_power {
        Some(PauseReason::OnBattery)
    } else {
        None
    };

    monitors
        .iter()
        .map(|m| {
            let reason = global.unwrap_or(PauseReason::Active);
            (m.device_name.clone(), reason)
        })
        .collect()
}

/// Stub battery saver query (returns `false` on non-Windows targets).
#[must_use]
pub fn query_battery_saver_active() -> bool {
    false
}

/// Stub battery power query (returns `false` on non-Windows targets).
#[must_use]
pub fn query_on_battery_power() -> bool {
    false
}

/// Stub live pause signals sampler.
#[must_use]
pub fn sample_live_pause_signals(_monitors: &[MonitorInfo]) -> PauseSignals {
    PauseSignals::default()
}

/// Cursor position snapshot projected onto a monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorSnapshot {
    /// Device name of the monitor under the cursor.
    pub monitor_device: String,
    /// Cursor position in virtual screen pixels.
    pub screen_xy: (i32, i32),
    /// Cursor position relative to the monitor origin.
    pub local_px: (i32, i32),
    /// Normalized cursor coordinates `[0.0, 1.0]`.
    pub normalized_xy: (f32, f32),
    /// Whether the cursor is currently over the desktop surface.
    pub over_desktop: bool,
}

/// Stub cursor sampler.
#[must_use]
pub fn sample_cursor_snapshot(_monitors: &[MonitorInfo]) -> Option<CursorSnapshot> {
    None
}

/// Stub cursor projection.
#[must_use]
pub fn project_cursor_to_monitors(
    _screen_x: i32,
    _screen_y: i32,
    _monitors: &[MonitorInfo],
) -> Option<CursorSnapshot> {
    None
}

/// Stub left mouse button poll `(down, just_pressed)`.
#[must_use]
pub fn poll_left_mouse_button() -> (bool, bool) {
    (false, false)
}

/// Embedding strategy enum (kept for cross-platform API parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingMode {
    /// Windows 11 24H2 Raised Desktop.
    RaisedDesktopProgmanChild,
    /// Classic sibling `WorkerW`.
    ClassicWorkerWSibling,
    /// `Progman` child `WorkerW` fallback.
    ProgmanChildWorkerWFallback,
}

/// Diagnostic desktop hierarchy snapshot.
#[derive(Debug, Clone, Default)]
pub struct DesktopHierarchySnapshot {
    /// `Progman` handle (0 on non-Windows).
    pub progman: isize,
    /// `Progman` ex-style (0 on non-Windows).
    pub progman_ex_style: u32,
    /// Whether `WS_EX_NOREDIRECTIONBITMAP` is set.
    pub progman_has_no_redirection_bitmap: bool,
    /// Direct child `SHELLDLL_DefView`.
    pub progman_child_defview: Option<isize>,
    /// Direct child `WorkerW`.
    pub progman_child_workerw: Option<isize>,
    /// Top-level `SHELLDLL_DefView` owner.
    pub top_level_defview_owner: Option<(isize, String)>,
    /// Classic sibling `WorkerW`.
    pub classic_sibling_workerw: Option<isize>,
    /// `Progman` bounds.
    pub progman_rect: Option<PixelRect>,
}

impl fmt::Display for DesktopHierarchySnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Desktop Hierarchy Snapshot (unsupported on this platform)"
        )
    }
}

/// Placeholder native window handle matching `HWND`'s `.0` tuple field shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StubHwnd(pub *mut std::ffi::c_void);

/// Resolved desktop embedding target.
#[derive(Debug, Clone)]
pub struct DesktopEmbedTarget {
    /// Selected strategy.
    pub mode: EmbeddingMode,
    /// Placeholder parent window handle (null on non-Windows).
    pub parent_hwnd: StubHwnd,
    /// Placeholder sibling Z-order handle.
    pub insert_after_hwnd: Option<StubHwnd>,
    /// Diagnostic snapshot.
    pub snapshot: DesktopHierarchySnapshot,
}

/// Composition hint enum (kept for cross-platform API parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceCompositionHint {
    /// Classic layered child window.
    LayeredChild,
    /// DirectComposition child window.
    DirectCompositionChild,
}

/// Stub top-level shell window list.
#[must_use]
pub fn list_top_level_shell_windows() -> (usize, Vec<(isize, String)>) {
    (0, Vec::new())
}

/// Stub desktop hierarchy inspection.
pub fn inspect_desktop_hierarchy() -> Result<DesktopHierarchySnapshot> {
    Err(DesktopHostError::UnsupportedPlatform(
        "inspect_desktop_hierarchy",
    ))
}

/// Stub desktop probe.
pub fn probe_and_prepare_desktop() -> Result<DesktopEmbedTarget> {
    Err(DesktopHostError::UnsupportedPlatform(
        "probe_and_prepare_desktop",
    ))
}

/// Stub desktop attach.
pub fn attach_window_to_desktop(
    _child_hwnd: isize,
    _target: &DesktopEmbedTarget,
    _rect: PixelRect,
    _hint: SurfaceCompositionHint,
) -> Result<()> {
    Err(DesktopHostError::UnsupportedPlatform(
        "attach_window_to_desktop",
    ))
}

/// No-op on non-Windows targets.
pub fn refresh_desktop_surface(_parent_hwnd: StubHwnd) {}

/// Embedded window inspection snapshot.
#[derive(Debug, Clone, Default)]
pub struct EmbeddedWindowInspection {
    /// Native window handle.
    pub hwnd: isize,
    /// Parent window handle.
    pub parent: Option<isize>,
    /// Previous sibling in Z-order.
    pub prev_in_z_order: Option<isize>,
    /// Screen-space rectangle.
    pub screen_rect: Option<PixelRect>,
}

/// Stub wallpaper window handle on non-Windows targets.
#[derive(Debug)]
pub struct WallpaperWindow {
    monitor: MonitorInfo,
    local_rect: PixelRect,
    composition_hint: SurfaceCompositionHint,
}

impl WallpaperWindow {
    /// Not yet implemented on non-Windows targets.
    pub fn create_embedded(
        _monitor: MonitorInfo,
        _target: &DesktopEmbedTarget,
        _composition_hint: SurfaceCompositionHint,
    ) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("WallpaperWindow"))
    }

    /// Returns the raw handle (0 on stub).
    #[must_use]
    pub fn hwnd_isize(&self) -> isize {
        0
    }

    /// Returns the monitor metadata.
    #[must_use]
    pub const fn monitor(&self) -> &MonitorInfo {
        &self.monitor
    }

    /// Returns the local rectangle.
    #[must_use]
    pub const fn local_rect(&self) -> PixelRect {
        self.local_rect
    }

    /// Returns the composition hint.
    #[must_use]
    pub const fn composition_hint(&self) -> SurfaceCompositionHint {
        self.composition_hint
    }

    /// No-op fill stub.
    pub fn fill_solid_gdi(&self, _r: u8, _g: u8, _b: u8) -> Result<()> {
        Err(DesktopHostError::UnsupportedPlatform("fill_solid_gdi"))
    }

    /// Returns default inspection data.
    #[must_use]
    pub fn inspect_live_state(&self) -> EmbeddedWindowInspection {
        EmbeddedWindowInspection::default()
    }
}

impl HasWindowHandle for WallpaperWindow {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for WallpaperWindow {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

/// Stub synthetic host window.
#[derive(Debug)]
pub struct Synthetic24h2Host;

impl Synthetic24h2Host {
    /// Not supported on non-Windows targets.
    pub fn create(_bounds: PixelRect) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("Synthetic24h2Host"))
    }

    /// Returns an unavailable embed target.
    #[must_use]
    pub fn as_embed_target(&self) -> DesktopEmbedTarget {
        DesktopEmbedTarget {
            mode: EmbeddingMode::RaisedDesktopProgmanChild,
            parent_hwnd: StubHwnd(std::ptr::null_mut()),
            insert_after_hwnd: None,
            snapshot: DesktopHierarchySnapshot::default(),
        }
    }

    /// Returns 0 on non-Windows stub.
    #[must_use]
    pub fn overlay_hwnd_isize(&self) -> isize {
        0
    }

    /// Returns 0 on non-Windows stub.
    #[must_use]
    pub fn parent_hwnd_isize(&self) -> isize {
        0
    }
}

/// High-level events produced by [`DesktopHost::poll_events`].
#[derive(Debug, Default)]
pub struct HostFrameEvents {
    /// Monitor topology diff.
    pub topology_diff: MonitorTopologyDiff,
    /// Whether the shell restarted and windows were re-embedded.
    pub explorer_reattached: bool,
    /// Latest cursor snapshot.
    pub cursor: Option<CursorSnapshot>,
    /// Current per-monitor pause reasons.
    pub pause_states: Arc<HashMap<String, PauseReason>>,
    /// Whether a per-app rule requests muting audio.
    pub app_rule_mute: bool,
    /// Whether quit was requested.
    pub quit_requested: bool,
}

impl HostFrameEvents {
    /// Returns `true` if every monitor in `pause_states` is currently paused.
    #[must_use]
    pub fn all_monitors_paused(&self) -> bool {
        !self.pause_states.is_empty() && self.pause_states.values().all(|r| r.is_paused())
    }
}

/// Configuration for [`DesktopHost`].
#[derive(Debug, Clone)]
pub struct DesktopHostConfig {
    /// Composition style hint.
    pub composition_hint: SurfaceCompositionHint,
    /// Automatic pause policy.
    pub pause_policy: PausePolicy,
    /// Enable raw mouse input tracking.
    pub enable_raw_mouse_input: bool,
    /// Use a synthetic host instead of live desktop shell.
    pub synthetic_host: bool,
    /// Optional target monitor device name.
    pub target_monitor: Option<String>,
    /// Keep newly created windows hidden until revealed.
    pub start_hidden: bool,
    /// Span a single window across all monitors.
    pub span_all_monitors: bool,
}

impl Default for DesktopHostConfig {
    fn default() -> Self {
        Self {
            composition_hint: SurfaceCompositionHint::DirectCompositionChild,
            pause_policy: PausePolicy::default(),
            enable_raw_mouse_input: true,
            synthetic_host: false,
            target_monitor: None,
            start_hidden: false,
            span_all_monitors: false,
        }
    }
}

/// Stub multi-monitor desktop host on non-Windows targets.
#[derive(Debug)]
pub struct DesktopHost {
    windows: Vec<WallpaperWindow>,
    target: DesktopEmbedTarget,
    pause_states: HashMap<String, PauseReason>,
}

impl DesktopHost {
    /// Returns `UnsupportedPlatform` on non-Windows targets until Phase 2 AppKit host lands.
    pub fn new(_config: DesktopHostConfig) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("DesktopHost"))
    }

    /// Returns active wallpaper windows.
    #[must_use]
    pub fn windows(&self) -> &[WallpaperWindow] {
        &self.windows
    }

    /// No-op on stub.
    pub fn reveal_windows(&self) {}

    /// Returns embed target metadata.
    #[must_use]
    pub const fn embed_target(&self) -> &DesktopEmbedTarget {
        &self.target
    }

    /// Returns current pause states.
    #[must_use]
    pub fn pause_states(&self) -> &HashMap<String, PauseReason> {
        &self.pause_states
    }

    /// Returns last cursor snapshot.
    #[must_use]
    pub const fn last_cursor(&self) -> Option<&CursorSnapshot> {
        None
    }

    /// Samples cursor position (no-op on stub).
    pub fn sample_cursor_now(&mut self) -> Option<&CursorSnapshot> {
        None
    }

    /// Enables raw mouse input (no-op on stub).
    pub fn enable_raw_mouse_input_now(&self) -> Result<()> {
        Ok(())
    }

    /// Returns `(down_count, up_count)`.
    #[must_use]
    pub fn take_raw_left_button_events(&self) -> (u32, u32) {
        (0, 0)
    }

    /// Sleeps up to `timeout_ms`.
    pub fn wait_for_events(&self, timeout_ms: u32) {
        std::thread::sleep(Duration::from_millis(u64::from(timeout_ms)));
    }

    /// Polls events (returns empty frame events on stub).
    pub fn poll_events(&mut self, _check_pause_now: bool) -> Result<HostFrameEvents> {
        Ok(HostFrameEvents::default())
    }
}

/// Configuration for launching an external application wallpaper.
#[derive(Debug, Clone)]
pub struct AppWallpaperConfig {
    /// Executable path.
    pub executable: PathBuf,
    /// Optional working directory.
    pub working_dir: Option<PathBuf>,
    /// Command-line arguments.
    pub args: Vec<String>,
    /// Discovery timeout for the child window.
    pub window_discover_timeout: Duration,
}

impl AppWallpaperConfig {
    /// Creates a new configuration for `executable`.
    #[must_use]
    pub fn new(executable: PathBuf) -> Self {
        Self {
            executable,
            working_dir: None,
            args: Vec::new(),
            window_discover_timeout: Duration::from_secs(10),
        }
    }
}

/// Stub embedded application wallpaper.
#[derive(Debug)]
pub struct EmbeddedAppWallpaper;

impl Drop for EmbeddedAppWallpaper {
    fn drop(&mut self) {}
}

impl EmbeddedAppWallpaper {
    /// Not supported on non-Windows targets.
    pub fn launch_into(_host_window: &WallpaperWindow, _cfg: &AppWallpaperConfig) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform(
            "EmbeddedAppWallpaper",
        ))
    }

    /// Returns 0 on stub.
    #[must_use]
    pub fn pid(&self) -> u32 {
        0
    }

    /// Returns 0 on stub.
    #[must_use]
    pub fn child_hwnd_isize(&self) -> isize {
        0
    }

    /// Always returns `false` on stub.
    pub fn is_alive(&mut self) -> bool {
        false
    }

    /// No-op resize.
    pub fn resize(&mut self, _width: u32, _height: u32) {}

    /// No-op pause.
    pub fn set_paused(&mut self, _paused: bool) {}
}

/// User action triggered from the system tray icon menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Open the manager UI.
    OpenUi,
    /// Advance to the next wallpaper.
    NextWallpaper,
    /// Pause or resume wallpaper rendering.
    TogglePause,
    /// Mute or unmute wallpaper audio.
    ToggleMute,
    /// Reload the active wallpaper.
    Reload,
    /// Exit the application.
    Exit,
}

/// Stub system tray icon on non-Windows targets.
#[derive(Debug)]
pub struct SystemTrayIcon;

impl Drop for SystemTrayIcon {
    fn drop(&mut self) {}
}

impl SystemTrayIcon {
    /// Not yet implemented on non-Windows targets.
    pub fn new(_tooltip: &str) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("SystemTrayIcon"))
    }

    /// Not yet implemented on non-Windows targets.
    pub fn new_with_ui(_tooltip: &str) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("SystemTrayIcon"))
    }

    /// Not yet implemented on non-Windows targets.
    pub fn new_with_ui_and_icon(_tooltip: &str, _custom_icon_png: Option<&[u8]>) -> Result<Self> {
        Err(DesktopHostError::UnsupportedPlatform("SystemTrayIcon"))
    }

    /// No-op status update.
    pub fn update_status(&mut self, _paused: bool, _muted: bool, _tooltip: &str) {}

    /// Returns no commands.
    pub fn poll_commands(&mut self) -> Vec<TrayCommand> {
        Vec::new()
    }
}

/// No-op on non-Windows targets.
pub fn trim_process_working_set() {}

/// No-op on non-Windows targets.
pub fn lower_process_priority_below_normal() {}

/// No-op on non-Windows targets.
pub fn trim_process_tree_working_sets() {}

/// No-op on non-Windows targets.
pub fn trim_webview_children_working_sets() {}

/// No-op on non-Windows targets.
pub fn lower_process_tree_priority_below_normal() {}

/// No-op on non-Windows targets.
pub fn signal_named_event(_name: &str) {}
