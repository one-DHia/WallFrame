//! Native macOS desktop wallpaper manager (`WallFrame.app`).
//!
//! Supports local videos (MP4/MOV/WebM/MKV), images/GIFs, HTML wallpapers (`WKWebView`),
//! and native Metal live rendering for Live2D (`.model3.json`) and Wallpaper Engine scenes
//! (`.pkg` / `scene.json`) behind macOS Finder icons at `kCGDesktopWindowLevel`.

#[cfg(target_os = "macos")]
mod macos_impl {
    use std::borrow::Cow;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use frame_render::{
        Dx12PresentationMode, GpuContext, GpuContextConfig, GpuPowerProfile,
        GraphicsBackendPreference, Live2DRenderer, SceneAlignment, SceneAssetSource,
        SceneMonitorSurface, SceneRenderer,
    };
    use frame_web::{
        MediaWallpaperConfig, MediaWallpaperView, WebWallpaperConfig, WebWallpaperView,
        resolve_web_wallpaper_input,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
        NSApplicationDelegate, NSBackingStoreType, NSColor, NSImage, NSMenu, NSMenuItem,
        NSModalResponseOK, NSOpenPanel, NSScreen, NSStatusBar, NSStatusItem, NSWindow,
        NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace, NSWorkspaceDidWakeNotification,
        NSWorkspaceSessionDidBecomeActiveNotification,
        NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillSleepNotification,
    };
    use objc2_core_graphics::{CGWindowLevelForKey, CGWindowLevelKey};
    use objc2_foundation::{
        NSData, NSDate, NSDefaultRunLoopMode, NSDictionary, NSDistributedNotificationCenter,
        NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSSize, NSString,
        NSURL, ns_string,
    };
    use raw_window_handle::{
        AppKitDisplayHandle, AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
        HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
    };
    use serde::{Deserialize, Serialize};
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::http::{Request, Response, StatusCode, header};
    use wry::{Rect, WebView, WebViewBuilder};

    const UI_HTML: &str = include_str!("ui.html");
    const LOGO_PNG: &[u8] = include_bytes!("../assets/icon.png");
    const UI_SCHEME: &str = "wallframeui";
    const MAX_SAVED_WALLPAPERS: usize = 50;
    const LAUNCH_AGENT_LABEL: &str = "com.wallframe.app";
    const OLD_LAUNCH_AGENT_LABEL: &str = "com.framerust.app";

    struct ViewHandleWrapper {
        ns_view: NonNull<c_void>,
    }

    impl HasWindowHandle for ViewHandleWrapper {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let handle = AppKitWindowHandle::new(self.ns_view);
            // SAFETY: `self.ns_view` points to a live `NSView` owned by its retaining `NSWindow`.
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(handle)) })
        }
    }

    impl HasDisplayHandle for ViewHandleWrapper {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            let handle = AppKitDisplayHandle::new();
            // SAFETY: AppKit display handle has no lifetime requirements.
            Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::AppKit(handle)) })
        }
    }

    enum ActiveWallpaperView {
        Web(WebWallpaperView),
        Media(MediaWallpaperView),
        Live2D {
            gpu: Arc<GpuContext>,
            surface: wgpu::Surface<'static>,
            config: wgpu::SurfaceConfiguration,
            renderer: Box<Live2DRenderer>,
            last_step: Instant,
        },
        Scene {
            gpu: Arc<GpuContext>,
            surface: SceneMonitorSurface,
            renderer: Box<SceneRenderer>,
            start_time: Instant,
        },
    }

    impl ActiveWallpaperView {
        fn set_paused(&mut self, paused: bool) {
            match self {
                Self::Web(v) => {
                    let _ = v.set_paused(paused);
                }
                Self::Media(v) => v.set_paused(paused),
                Self::Live2D { last_step, .. } => {
                    if !paused {
                        *last_step = Instant::now();
                    }
                }
                Self::Scene { .. } => {}
            }
        }

        fn set_muted(&mut self, muted: bool) {
            match self {
                Self::Web(v) => v.set_muted(muted),
                Self::Media(v) => v.set_muted(muted),
                Self::Live2D { .. } | Self::Scene { .. } => {}
            }
        }

        fn render_frame_if_metal(&mut self) {
            match self {
                Self::Web(_) | Self::Media(_) => {}
                Self::Live2D {
                    gpu,
                    surface,
                    config,
                    renderer,
                    last_step,
                } => {
                    let now = Instant::now();
                    let dt = now
                        .saturating_duration_since(*last_step)
                        .as_secs_f32()
                        .clamp(0.0, 0.1);
                    *last_step = now;
                    renderer.step(dt);

                    let tex = match surface.get_current_texture() {
                        wgpu::CurrentSurfaceTexture::Success(t)
                        | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                        wgpu::CurrentSurfaceTexture::Outdated
                        | wgpu::CurrentSurfaceTexture::Lost => {
                            surface.configure(gpu.device(), config);
                            return;
                        }
                        wgpu::CurrentSurfaceTexture::Timeout
                        | wgpu::CurrentSurfaceTexture::Occluded
                        | wgpu::CurrentSurfaceTexture::Validation => return,
                    };
                    let view = tex
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    renderer.render_to_view(gpu, &view, config.width, config.height);
                    gpu.queue().present(tex);
                }
                Self::Scene {
                    gpu,
                    surface,
                    renderer,
                    start_time,
                } => {
                    let elapsed = start_time.elapsed().as_secs_f32();
                    let _ = surface.render_scene_frame(gpu, renderer, elapsed, None);
                }
            }
        }
    }

    struct DesktopSurface {
        // Drop view before its owning window.
        view: ActiveWallpaperView,
        window: Retained<NSWindow>,
    }

    impl Drop for DesktopSurface {
        fn drop(&mut self) {
            self.window.orderOut(None);
            self.window.close();
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SavedWallpaperEntry {
        path: String,
        title: String,
        kind: String,
        #[serde(default)]
        exists: bool,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SavedState {
        #[serde(default)]
        active_path: Option<String>,
        #[serde(default)]
        active_title: Option<String>,
        #[serde(default = "default_muted")]
        muted: bool,
        #[serde(default = "default_fit")]
        object_fit: String,
        #[serde(default)]
        saved_wallpapers: Vec<SavedWallpaperEntry>,
    }

    fn default_muted() -> bool {
        true
    }

    fn default_fit() -> String {
        "cover".to_string()
    }

    impl Default for SavedState {
        fn default() -> Self {
            Self {
                active_path: None,
                active_title: None,
                muted: true,
                object_fit: default_fit(),
                saved_wallpapers: Vec::new(),
            }
        }
    }

    fn app_data_dir() -> PathBuf {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support/WallFrame"))
            .unwrap_or_else(std::env::temp_dir)
    }

    fn thumbs_dir() -> PathBuf {
        app_data_dir().join("thumbs")
    }

    fn settings_path() -> PathBuf {
        app_data_dir().join("settings.json")
    }

    fn launch_agent_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library/LaunchAgents")
                .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
        })
    }

    fn is_autostart_enabled() -> bool {
        launch_agent_path().is_some_and(|p| p.is_file())
    }

    fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
        let path = launch_agent_path().ok_or_else(|| "HOME not set".to_string())?;
        if !enabled {
            if path.exists() {
                fs::remove_file(&path).map_err(|e| format!("remove LaunchAgent: {e}"))?;
            }
            if let Some(old_path) = std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join("Library/LaunchAgents")
                    .join(format!("{OLD_LAUNCH_AGENT_LABEL}.plist"))
            }) && old_path.exists()
            {
                let _ = fs::remove_file(old_path);
            }
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create LaunchAgents dir: {e}"))?;
        }
        let exe = std::env::current_exe().unwrap_or_else(|_| {
            PathBuf::from("/Applications/WallFrame.app/Contents/MacOS/WallFrame")
        });
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <false/>
</dict>
</plist>
"#,
            exe.display()
        );
        fs::write(&path, plist).map_err(|e| format!("write LaunchAgent: {e}"))?;
        Ok(())
    }

    fn path_hash_hex(path: &str) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in path.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{h:016x}")
    }

    fn find_model3_in_path(path: &Path) -> Option<PathBuf> {
        if path.is_file() {
            let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
            return if name.ends_with(".model3.json") {
                Some(path.to_path_buf())
            } else {
                None
            };
        }
        if path.is_dir()
            && let Ok(rd) = fs::read_dir(path)
        {
            for entry in rd.flatten() {
                let p = entry.path();
                if let Some(name) = p.file_name().and_then(|s| s.to_str())
                    && name.to_ascii_lowercase().ends_with(".model3.json")
                {
                    return Some(p);
                }
            }
        }
        None
    }

    fn is_scene_path(path: &Path) -> bool {
        if path.is_file() {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            return name.ends_with(".pkg") || name == "scene.json";
        }
        if path.is_dir() {
            if path.join("scene.json").is_file() || path.join("scene.pkg").is_file() {
                return true;
            }
            if let Ok(rd) = fs::read_dir(path) {
                return rd.flatten().any(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("pkg"))
                });
            }
        }
        false
    }

    fn classify_wallpaper_kind(path: &Path) -> &'static str {
        if find_model3_in_path(path).is_some() {
            return "Live2D";
        }
        if is_scene_path(path) {
            return "Scene";
        }
        if path.is_dir() {
            return "Web";
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "ogv" => "Video",
            "gif" => "GIF",
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "avif" | "svg" => "Image",
            "html" | "htm" => "Web",
            _ => "File",
        }
    }

    fn load_saved_state() -> SavedState {
        let mut state: SavedState = fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Drop any previously auto-installed built-in catalog path if still referenced.
        if let Some(active) = state.active_path.clone()
            && active.contains("/frame-rust/catalog/")
        {
            state.active_path = None;
            state.active_title = None;
        }
        state
            .saved_wallpapers
            .retain(|w| !w.path.contains("/frame-rust/catalog/"));
        for entry in &mut state.saved_wallpapers {
            entry.kind = classify_wallpaper_kind(Path::new(&entry.path)).to_string();
            entry.exists = Path::new(&entry.path).exists();
        }
        state
    }

    fn save_state(state: &SavedState) {
        let dir = app_data_dir();
        let _ = fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(state) {
            let _ = fs::write(settings_path(), json);
        }
    }

    fn remove_cached_thumb(path: &str) {
        let key = path_hash_hex(path);
        let cached = thumbs_dir().join(format!("{key}.png"));
        let _ = fs::remove_file(cached);
    }

    fn ensure_video_thumbnail(video_path: &Path) -> Option<PathBuf> {
        let dir = thumbs_dir();
        let _ = fs::create_dir_all(&dir);
        let key = path_hash_hex(&video_path.to_string_lossy());
        let cached = dir.join(format!("{key}.png"));
        if cached.is_file() {
            return Some(cached);
        }
        let work_dir = dir.join(format!("tmp-{key}"));
        let _ = fs::create_dir_all(&work_dir);
        let status = Command::new("/usr/bin/qlmanage")
            .args(["-t", "-s", "480", "-o"])
            .arg(&work_dir)
            .arg(video_path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok()?;
        let found = if status.success() {
            fs::read_dir(&work_dir).ok().and_then(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
            })
        } else {
            None
        };
        if let Some(src) = found {
            let _ = fs::rename(&src, &cached);
            let _ = fs::remove_dir_all(&work_dir);
            if cached.is_file() {
                return Some(cached);
            }
        } else {
            let _ = fs::remove_dir_all(&work_dir);
        }
        None
    }

    fn image_mime(path: &Path) -> &'static str {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            _ => "image/png",
        }
    }

    fn query_param_usize(query: &str, key: &str) -> Option<usize> {
        query.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k == key { v.parse().ok() } else { None }
        })
    }

    fn serve_ui_request(
        req: &Request<Vec<u8>>,
        saved_index: &Arc<Mutex<Vec<SavedWallpaperEntry>>>,
    ) -> Response<Cow<'static, [u8]>> {
        let path = req.uri().path().trim_start_matches('/');
        match path {
            "" | "index.html" => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Cow::Borrowed(UI_HTML.as_bytes()))
                .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice()))),
            "logo.png" => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/png")
                .body(Cow::Borrowed(LOGO_PNG))
                .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice()))),
            "thumb" => {
                let idx = req
                    .uri()
                    .query()
                    .and_then(|q| query_param_usize(q, "i"))
                    .unwrap_or(usize::MAX);
                let entry = saved_index
                    .lock()
                    .ok()
                    .and_then(|list| list.get(idx).cloned());
                let Some(entry) = entry else {
                    return Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Cow::Borrowed(b"".as_slice()))
                        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice())));
                };
                let p = Path::new(&entry.path);
                let folder = if p.is_dir() { Some(p) } else { p.parent() };
                let img_path = match entry.kind.as_str() {
                    "Image" | "GIF" if p.is_file() => Some(p.to_path_buf()),
                    "Video" if p.is_file() => ensure_video_thumbnail(p),
                    "Web" | "Scene" | "Live2D" => folder.and_then(|dir| {
                        ["preview.png", "preview.jpg", "preview.gif", "preview.svg"]
                            .iter()
                            .map(|n| dir.join(n))
                            .find(|cand| cand.is_file())
                    }),
                    _ => None,
                };
                if let Some(ip) = img_path
                    && let Ok(bytes) = fs::read(&ip)
                {
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, image_mime(&ip))
                        .header(header::CACHE_CONTROL, "no-store")
                        .body(Cow::Owned(bytes))
                        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice())));
                }
                Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .body(Cow::Borrowed(b"".as_slice()))
                    .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice())))
            }
            _ => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Cow::Borrowed(b"Not found".as_slice()))
                .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"".as_slice()))),
        }
    }

    fn export_lock_screen_image(path: &Path) -> Result<PathBuf, String> {
        let kind = classify_wallpaper_kind(path);
        let dest_dir = app_data_dir();
        let _ = fs::create_dir_all(&dest_dir);
        // Remove previous timestamped lockscreen snapshots so we don't accumulate files,
        // while always using a fresh filename so macOS never serves a stale cached picture.
        if let Ok(rd) = fs::read_dir(&dest_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if let Some(name) = p.file_name().and_then(|s| s.to_str())
                    && (name == "lockscreen.png"
                        || (name.starts_with("lockscreen-") && name.ends_with(".png")))
                {
                    let _ = fs::remove_file(p);
                }
            }
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dest = dest_dir.join(format!("lockscreen-{stamp}.png"));

        match kind {
            "Image" => {
                // Convert/copy directly to PNG so macOS always accepts it cleanly.
                let status = Command::new("/usr/bin/sips")
                    .args(["-s", "format", "png"])
                    .arg(path)
                    .args(["--out"])
                    .arg(&dest)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map_err(|e| format!("sips failed: {e}"))?;
                if status.success() && dest.is_file() {
                    Ok(dest)
                } else {
                    Ok(path.to_path_buf())
                }
            }
            "Video" => {
                let work_dir = dest_dir.join("tmp-lockscreen");
                let _ = fs::remove_dir_all(&work_dir);
                let _ = fs::create_dir_all(&work_dir);
                let status = Command::new("/usr/bin/qlmanage")
                    .args(["-t", "-s", "1920", "-o"])
                    .arg(&work_dir)
                    .arg(path)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map_err(|e| format!("qlmanage failed: {e}"))?;
                let found = if status.success() {
                    fs::read_dir(&work_dir).ok().and_then(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
                    })
                } else {
                    None
                };
                if let Some(src) = found {
                    let _ = fs::remove_file(&dest);
                    fs::rename(&src, &dest).map_err(|e| format!("save lockscreen image: {e}"))?;
                    let _ = fs::remove_dir_all(&work_dir);
                    Ok(dest)
                } else {
                    let _ = fs::remove_dir_all(&work_dir);
                    Err("Could not extract a frame from this video".to_string())
                }
            }
            "GIF" => {
                let status = Command::new("/usr/bin/sips")
                    .args(["-s", "format", "png"])
                    .arg(path)
                    .args(["--out"])
                    .arg(&dest)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map_err(|e| format!("sips failed: {e}"))?;
                if status.success() && dest.is_file() {
                    Ok(dest)
                } else {
                    Err("Could not export a frame from this GIF".to_string())
                }
            }
            _ => {
                let folder = if path.is_dir() {
                    Some(path)
                } else {
                    path.parent()
                };
                let preview = folder.and_then(|dir| {
                    ["preview.png", "preview.jpg", "preview.jpeg"]
                        .iter()
                        .map(|n| dir.join(n))
                        .find(|cand| cand.is_file())
                });
                if let Some(src) = preview {
                    fs::copy(&src, &dest).map_err(|e| format!("copy preview: {e}"))?;
                    Ok(dest)
                } else {
                    Err("No preview image available for this wallpaper type".to_string())
                }
            }
        }
    }

    fn apply_macos_desktop_and_lock_screen(
        mtm: MainThreadMarker,
        wallpaper_path: &Path,
    ) -> Result<(), String> {
        let img_path = export_lock_screen_image(wallpaper_path)?;
        let ns_path = NSString::from_str(&img_path.to_string_lossy());
        let url = NSURL::fileURLWithPath(&ns_path);
        let workspace = NSWorkspace::sharedWorkspace();
        let screens = NSScreen::screens(mtm);
        let opts = NSDictionary::new();
        let mut last_err = None;
        for i in 0..screens.len() {
            let screen = screens.objectAtIndex(i);
            // SAFETY: `url` is a valid local file URL, `screen` is a live `NSScreen`,
            // and `opts` is an empty `NSDictionary`.
            if let Err(e) = unsafe {
                workspace.setDesktopImageURL_forScreen_options_error(&url, &screen, &opts)
            } {
                last_err = Some(format!("NSWorkspace error: {e}"));
            }
        }
        if last_err.is_some() {
            let script = format!(
                "tell application \"System Events\" to tell every desktop to set picture to POSIX file \"{}\"",
                img_path.to_string_lossy().replace('"', "\\\"")
            );
            let status = Command::new("/usr/bin/osascript")
                .args(["-e", &script])
                .status()
                .map_err(|e| format!("osascript failed: {e}"))?;
            if !status.success() {
                return Err(last_err.unwrap_or_else(|| "Failed to set desktop image".to_string()));
            }
        }
        Ok(())
    }

    fn install_and_activate_screensaver(
        active_path: Option<&Path>,
        object_fit: &str,
    ) -> Result<(), String> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "HOME not set".to_string())?;
        let dest_dir = home.join("Library/Screen Savers");
        let dest_saver = dest_dir.join("WallFrame.saver");
        fs::create_dir_all(&dest_dir).map_err(|e| format!("create Screen Savers dir: {e}"))?;

        let bundled = std::env::current_exe().ok().and_then(|e| {
            e.parent()
                .and_then(|p| p.parent())
                .map(|c| c.join("Resources/WallFrame.saver"))
        });
        if let Some(src) = bundled
            && src.is_dir()
        {
            if dest_saver.exists() {
                let _ = fs::remove_dir_all(&dest_saver);
            }
            let status = Command::new("/bin/cp")
                .args(["-R"])
                .arg(&src)
                .arg(&dest_saver)
                .status()
                .map_err(|e| format!("copy WallFrame.saver: {e}"))?;
            if !status.success() {
                return Err(
                    "Failed to copy WallFrame.saver into ~/Library/Screen Savers".to_string(),
                );
            }
        } else if !dest_saver.is_dir() {
            return Err("WallFrame.saver bundle not found".to_string());
        }

        // Embed the active wallpaper INSIDE WallFrame.saver/Contents/Resources so macOS's
        // sandboxed `legacyScreenSaver` host can always read it without Desktop/TCC errors.
        let res_dir = dest_saver.join("Contents/Resources");
        fs::create_dir_all(&res_dir).map_err(|e| format!("create saver Resources dir: {e}"))?;
        if let Some(wp) = active_path
            && wp.is_file()
        {
            let ext = wp
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
                .to_ascii_lowercase();
            let file_name = format!("wallpaper.{ext}");
            let target = res_dir.join(&file_name);
            let _ = fs::copy(wp, &target);
            let cfg = serde_json::json!({
                "file": file_name,
                "objectFit": object_fit,
            });
            let _ = fs::write(res_dir.join("config.json"), cfg.to_string());
        }

        // Re-sign after modifying bundle Resources so macOS accepts the saver cleanly.
        let _ = Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&dest_saver)
            .status();

        // Reload legacyScreenSaver host so it picks up the fresh bundle.
        let _ = Command::new("/usr/bin/killall")
            .arg("legacyScreenSaver")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        let path_str = dest_saver.to_string_lossy();
        let status = Command::new("/usr/bin/defaults")
            .args([
                "-currentHost",
                "write",
                "com.apple.screensaver",
                "moduleDict",
                "-dict",
                "moduleName",
                "WallFrame",
                "path",
                &path_str,
                "type",
                "-int",
                "0",
            ])
            .status()
            .map_err(|e| format!("set active screensaver: {e}"))?;
        if !status.success() {
            return Err("macOS could not activate WallFrame screensaver".to_string());
        }
        Ok(())
    }

    #[derive(Debug, Deserialize)]
    #[serde(tag = "cmd", rename_all = "camelCase")]
    enum UiCmd {
        Bootstrap,
        ApplySaved {
            path: String,
        },
        SetLockScreen {
            path: String,
        },
        SetScreensaver,
        PreviewScreensaver,
        RemoveSaved {
            path: String,
        },
        OpenLocalFile,
        TogglePause,
        ToggleMute,
        Stop,
        OpenDataFolder,
        SetFit {
            #[serde(rename = "objectFit")]
            object_fit: String,
        },
        SetAutostart {
            enabled: bool,
        },
    }

    #[derive(Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct UiStatePayload {
        saved_wallpapers: Vec<SavedWallpaperEntry>,
        active_path: Option<String>,
        active_title: Option<String>,
        paused: bool,
        system_paused: bool,
        muted: bool,
        object_fit: String,
        autostart: bool,
        screen_count: usize,
        error: Option<String>,
        notice: Option<String>,
    }

    struct AppState {
        mtm: MainThreadMarker,
        saved: SavedState,
        paused: bool,
        system_paused: bool,
        last_error: Option<String>,
        last_notice: Option<String>,
        surfaces: Vec<DesktopSurface>,
        pending_cmds: Vec<UiCmd>,
        ui_webview: Option<WebView>,
        saved_index: Arc<Mutex<Vec<SavedWallpaperEntry>>>,
    }

    impl AppState {
        fn alignment(&self) -> SceneAlignment {
            match self.saved.object_fit.as_str() {
                "contain" => SceneAlignment::Contain,
                "fill" => SceneAlignment::Stretch,
                _ => SceneAlignment::Cover,
            }
        }

        fn effective_paused(&self) -> bool {
            self.paused || self.system_paused
        }

        fn apply_effective_pause(&mut self) {
            let p = self.effective_paused();
            for s in &mut self.surfaces {
                s.view.set_paused(p);
            }
        }

        fn build_payload(&self) -> UiStatePayload {
            let screen_count = NSScreen::screens(self.mtm).len();
            let mut saved_wallpapers = self.saved.saved_wallpapers.clone();
            for entry in &mut saved_wallpapers {
                entry.exists = Path::new(&entry.path).exists();
            }
            UiStatePayload {
                saved_wallpapers,
                active_path: self.saved.active_path.clone(),
                active_title: self.saved.active_title.clone(),
                paused: self.paused,
                system_paused: self.system_paused,
                muted: self.saved.muted,
                object_fit: self.saved.object_fit.clone(),
                autostart: is_autostart_enabled(),
                screen_count,
                error: self.last_error.clone(),
                notice: self.last_notice.clone(),
            }
        }

        fn push_state_to_ui(&self) {
            if let Ok(mut guard) = self.saved_index.lock() {
                *guard = self.saved.saved_wallpapers.clone();
            }
            if let Some(wv) = &self.ui_webview
                && let Ok(json) = serde_json::to_string(&self.build_payload())
            {
                let js =
                    format!("window.__frameReceiveState && window.__frameReceiveState({json});");
                let _ = wv.evaluate_script(&js);
            }
        }

        fn record_saved_wallpaper(&mut self, path: &Path, title: &str) {
            let path_str = path.to_string_lossy().into_owned();
            let entry = SavedWallpaperEntry {
                path: path_str.clone(),
                title: title.to_string(),
                kind: classify_wallpaper_kind(path).to_string(),
                exists: path.exists(),
            };
            self.saved.saved_wallpapers.retain(|w| w.path != path_str);
            self.saved.saved_wallpapers.insert(0, entry);
            self.saved.saved_wallpapers.truncate(MAX_SAVED_WALLPAPERS);
        }

        fn remove_saved_wallpaper(&mut self, path: &str) {
            self.saved.saved_wallpapers.retain(|w| w.path != path);
            remove_cached_thumb(path);
            save_state(&self.saved);
        }

        fn apply_local_path(&mut self, path: &Path) {
            if !path.exists() {
                self.last_error = Some(format!("File not found: {}", path.display()));
                return;
            }
            let title = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Local Wallpaper".to_string());
            self.saved.active_path = Some(path.to_string_lossy().into_owned());
            self.saved.active_title = Some(title.clone());
            self.record_saved_wallpaper(path, &title);
            self.paused = false;
            self.last_error = None;
            save_state(&self.saved);
            self.rebuild_desktop_surfaces(path);
        }

        fn stop_wallpaper(&mut self) {
            self.surfaces.clear();
            self.saved.active_path = None;
            self.saved.active_title = None;
            self.paused = false;
            self.last_error = None;
            save_state(&self.saved);
        }

        fn has_metal_surfaces(&self) -> bool {
            self.surfaces.iter().any(|s| {
                matches!(
                    s.view,
                    ActiveWallpaperView::Live2D { .. } | ActiveWallpaperView::Scene { .. }
                )
            })
        }

        fn build_gpu_for_window(
            handle: &ViewHandleWrapper,
        ) -> Result<(Arc<GpuContext>, wgpu::Surface<'static>), String> {
            let gpu_cfg = GpuContextConfig {
                backend: GraphicsBackendPreference::Dx12,
                dx12_presentation: Dx12PresentationMode::DirectCompositionVisual,
                power_profile: GpuPowerProfile::LowPower,
                allow_software_fallback: true,
            };
            let instance = GpuContext::create_instance(gpu_cfg);
            // SAFETY: `handle` points to a live `NSView` owned by the `DesktopSurface::window`
            // stored alongside the surface and dropped strictly after `view`.
            let surface = unsafe { GpuContext::create_surface_for_window(&instance, handle) }
                .map_err(|e| e.to_string())?;
            let gpu =
                GpuContext::new(instance, Some(&surface), gpu_cfg).map_err(|e| e.to_string())?;
            Ok((Arc::new(gpu), surface))
        }

        fn rebuild_desktop_surfaces(&mut self, path: &Path) {
            self.surfaces.clear();
            let screens = NSScreen::screens(self.mtm);
            let desktop_level =
                CGWindowLevelForKey(CGWindowLevelKey::DesktopWindowLevelKey) as isize;
            let model3 = find_model3_in_path(path);
            let is_scene = model3.is_none() && is_scene_path(path);
            let is_web_target = model3.is_none()
                && !is_scene
                && (path.is_dir()
                    || path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")
                    }));
            let web_resolved = if is_web_target {
                resolve_web_wallpaper_input(path).ok()
            } else {
                None
            };
            let alignment = self.alignment();

            for i in 0..screens.len() {
                let screen = screens.objectAtIndex(i);
                let frame = screen.frame();
                let backing = screen.backingScaleFactor();
                let logical_w = frame.size.width.max(1.0) as u32;
                let logical_h = frame.size.height.max(1.0) as u32;
                let phys_w = (frame.size.width * backing).max(1.0) as u32;
                let phys_h = (frame.size.height * backing).max(1.0) as u32;

                // SAFETY: Creating a borderless desktop-level `NSWindow` on the main thread
                // matching this `NSScreen`'s frame.
                let window = unsafe {
                    NSWindow::initWithContentRect_styleMask_backing_defer(
                        self.mtm.alloc::<NSWindow>(),
                        frame,
                        NSWindowStyleMask::Borderless,
                        NSBackingStoreType::Buffered,
                        false,
                    )
                };
                window.setLevel(desktop_level);
                window.setOpaque(true);
                window.setHasShadow(false);
                window.setIgnoresMouseEvents(true);
                window.setBackgroundColor(Some(&NSColor::blackColor()));
                window.setCollectionBehavior(
                    NSWindowCollectionBehavior::CanJoinAllSpaces
                        | NSWindowCollectionBehavior::Stationary
                        | NSWindowCollectionBehavior::IgnoresCycle,
                );
                // SAFETY: `setReleasedWhenClosed(false)` prevents double-free since `Retained<NSWindow>`
                // manages the window lifetime.
                unsafe {
                    window.setReleasedWhenClosed(false);
                }

                let Some(content_view) = window.contentView() else {
                    self.last_error = Some("NSWindow returned no contentView".to_string());
                    continue;
                };
                content_view.setWantsLayer(true);
                let raw_ptr = Retained::as_ptr(&content_view) as *mut c_void;
                let Some(nn_ptr) = NonNull::new(raw_ptr) else {
                    continue;
                };
                let handle = ViewHandleWrapper { ns_view: nn_ptr };

                let view_res = if let Some(ref model3_path) = model3 {
                    Self::build_gpu_for_window(&handle).and_then(|(gpu, surface)| {
                        let config = gpu
                            .build_unorm_surface_config(&surface, phys_w, phys_h)
                            .map_err(|e| e.to_string())?;
                        surface.configure(gpu.device(), &config);
                        let mut renderer = Live2DRenderer::load(
                            &gpu,
                            model3_path,
                            config.format,
                            [0.06, 0.08, 0.12],
                            None,
                        )
                        .map_err(|e| e.to_string())?;
                        renderer.set_alignment(alignment);
                        Ok(ActiveWallpaperView::Live2D {
                            gpu,
                            surface,
                            config,
                            renderer: Box::new(renderer),
                            last_step: Instant::now(),
                        })
                    })
                } else if is_scene {
                    Self::build_gpu_for_window(&handle).and_then(|(gpu, surface)| {
                        let scene_surface = SceneMonitorSurface::new(&gpu, surface, phys_w, phys_h)
                            .map_err(|e| e.to_string())?;
                        let assets =
                            SceneAssetSource::open(path, None).map_err(|e| e.to_string())?;
                        let renderer = SceneRenderer::load_for_viewport(
                            &gpu,
                            &assets,
                            scene_surface.format(),
                            Some((phys_w, phys_h)),
                        )
                        .map_err(|e| e.to_string())?;
                        Ok(ActiveWallpaperView::Scene {
                            gpu,
                            surface: scene_surface,
                            renderer: Box::new(renderer),
                            start_time: Instant::now(),
                        })
                    })
                } else if let Some((root_dir, entry_file, project)) = web_resolved.clone() {
                    WebWallpaperView::build_for_window(
                        &handle,
                        WebWallpaperConfig {
                            root_dir,
                            entry_file,
                            width: logical_w,
                            height: logical_h,
                            target_fps: 30,
                            language: "en-US".to_string(),
                            project,
                            devtools: false,
                            muted: self.saved.muted,
                            render_scale_percent: 100,
                            high_perf_gpu: false,
                        },
                    )
                    .map(ActiveWallpaperView::Web)
                    .map_err(|e| e.to_string())
                } else {
                    MediaWallpaperView::build_for_window(
                        &handle,
                        MediaWallpaperConfig {
                            media_path: path.to_path_buf(),
                            width: logical_w,
                            height: logical_h,
                            object_fit: self.saved.object_fit.clone(),
                            muted: self.saved.muted,
                            volume: 0.5,
                            speed: 1.0,
                        },
                    )
                    .map(ActiveWallpaperView::Media)
                    .map_err(|e| e.to_string())
                };

                match view_res {
                    Ok(view) => {
                        window.orderBack(None);
                        self.surfaces.push(DesktopSurface { view, window });
                    }
                    Err(err) => {
                        window.close();
                        self.last_error = Some(err);
                    }
                }
            }
        }

        fn process_commands(&mut self) {
            let cmds = std::mem::take(&mut self.pending_cmds);
            if cmds.is_empty() {
                return;
            }
            for cmd in cmds {
                match cmd {
                    UiCmd::Bootstrap => {}
                    UiCmd::ApplySaved { path } => {
                        self.last_notice = None;
                        self.apply_local_path(Path::new(&path));
                    }
                    UiCmd::SetLockScreen { path } => {
                        match apply_macos_desktop_and_lock_screen(self.mtm, Path::new(&path)) {
                            Ok(()) => {
                                self.last_error = None;
                                self.last_notice =
                                    Some("Lock Screen & Desktop updated".to_string());
                            }
                            Err(err) => {
                                self.last_notice = None;
                                self.last_error = Some(err);
                            }
                        }
                    }
                    UiCmd::SetScreensaver => {
                        let active = self.saved.active_path.as_deref().map(Path::new);
                        match install_and_activate_screensaver(active, &self.saved.object_fit) {
                            Ok(()) => {
                                self.last_error = None;
                                self.last_notice =
                                    Some("WallFrame set as macOS Screensaver".to_string());
                            }
                            Err(err) => {
                                self.last_notice = None;
                                self.last_error = Some(err);
                            }
                        }
                    }
                    UiCmd::PreviewScreensaver => {
                        let active = self.saved.active_path.as_deref().map(Path::new);
                        let _ = install_and_activate_screensaver(active, &self.saved.object_fit);
                        let _ = Command::new("/usr/bin/open")
                            .args(["-a", "ScreenSaverEngine"])
                            .spawn();
                    }
                    UiCmd::RemoveSaved { path } => self.remove_saved_wallpaper(&path),
                    UiCmd::OpenLocalFile => {
                        let panel = NSOpenPanel::openPanel(self.mtm);
                        panel.setCanChooseFiles(true);
                        panel.setCanChooseDirectories(true);
                        panel.setAllowsMultipleSelection(false);
                        if panel.runModal() == NSModalResponseOK
                            && let Some(url) = panel.URL()
                            && let Some(path_str) = url.path()
                        {
                            let p = PathBuf::from(path_str.to_string());
                            self.apply_local_path(&p);
                        }
                    }
                    UiCmd::TogglePause => {
                        self.paused = !self.paused;
                        self.apply_effective_pause();
                    }
                    UiCmd::ToggleMute => {
                        self.saved.muted = !self.saved.muted;
                        save_state(&self.saved);
                        for s in &mut self.surfaces {
                            s.view.set_muted(self.saved.muted);
                        }
                    }
                    UiCmd::Stop => self.stop_wallpaper(),
                    UiCmd::OpenDataFolder => {
                        let dir = app_data_dir();
                        let _ = fs::create_dir_all(&dir);
                        let _ = Command::new("open").arg(&dir).spawn();
                    }
                    UiCmd::SetFit { object_fit } => {
                        self.saved.object_fit = object_fit;
                        save_state(&self.saved);
                        if let Some(p) = self.saved.active_path.clone() {
                            self.rebuild_desktop_surfaces(Path::new(&p));
                        }
                    }
                    UiCmd::SetAutostart { enabled } => {
                        if let Err(err) = set_autostart_enabled(enabled) {
                            self.last_error = Some(err);
                        } else {
                            self.last_error = None;
                        }
                    }
                }
            }
            self.push_state_to_ui();
        }
    }

    fn snapshot_screens(mtm: MainThreadMarker) -> Vec<(i64, i64, i64, i64)> {
        let screens = NSScreen::screens(mtm);
        (0..screens.len())
            .map(|i| {
                let f = screens.objectAtIndex(i).frame();
                (
                    f.origin.x.round() as i64,
                    f.origin.y.round() as i64,
                    f.size.width.round() as i64,
                    f.size.height.round() as i64,
                )
            })
            .collect()
    }

    #[derive(Debug, Clone, Copy)]
    enum TrayAction {
        ShowWindow,
        TogglePause,
        ToggleMute,
        SystemPause,
        SystemResume,
        Quit,
    }

    thread_local! {
        static TRAY_ACTIONS: RefCell<Vec<TrayAction>> = const { RefCell::new(Vec::new()) };
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[name = "WallFrameAppDelegate"]
        struct AppDelegate;

        unsafe impl NSObjectProtocol for AppDelegate {}

        unsafe impl NSApplicationDelegate for AppDelegate {
            #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
            fn should_reopen(&self, _sender: &NSApplication, _flag: bool) -> bool {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::ShowWindow));
                true
            }

            #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
            fn terminate_after_last_window(&self, _sender: &NSApplication) -> bool {
                false
            }
        }

        impl AppDelegate {
            #[unsafe(method(openManager:))]
            fn open_manager(&self, _sender: Option<&AnyObject>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::ShowWindow));
            }

            #[unsafe(method(togglePauseAction:))]
            fn toggle_pause_action(&self, _sender: Option<&AnyObject>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::TogglePause));
            }

            #[unsafe(method(toggleMuteAction:))]
            fn toggle_mute_action(&self, _sender: Option<&AnyObject>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::ToggleMute));
            }

            #[unsafe(method(quitAction:))]
            fn quit_action(&self, _sender: Option<&AnyObject>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::Quit));
            }

            #[unsafe(method(systemDidPause:))]
            fn system_did_pause(&self, _notif: Option<&NSNotification>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::SystemPause));
            }

            #[unsafe(method(systemDidResume:))]
            fn system_did_resume(&self, _notif: Option<&NSNotification>) {
                TRAY_ACTIONS.with(|q| q.borrow_mut().push(TrayAction::SystemResume));
            }
        }
    );

    fn register_system_lifecycle_observers(delegate: &AppDelegate) {
        let ws_center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: Selectors match `systemDidPause:` / `systemDidResume:` on `AppDelegate`,
        // which outlives the application run loop.
        unsafe {
            ws_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidPause:),
                Some(NSWorkspaceWillSleepNotification),
                None,
            );
            ws_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidResume:),
                Some(NSWorkspaceDidWakeNotification),
                None,
            );
            ws_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidPause:),
                Some(NSWorkspaceSessionDidResignActiveNotification),
                None,
            );
            ws_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidResume:),
                Some(NSWorkspaceSessionDidBecomeActiveNotification),
                None,
            );
        }

        let dist_center = NSDistributedNotificationCenter::defaultCenter();
        let locked_name = ns_string!("com.apple.screenIsLocked");
        let unlocked_name = ns_string!("com.apple.screenIsUnlocked");
        // SAFETY: Selectors match `systemDidPause:` / `systemDidResume:` on `AppDelegate`.
        unsafe {
            dist_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidPause:),
                Some(locked_name),
                None,
            );
            dist_center.addObserver_selector_name_object(
                delegate,
                sel!(systemDidResume:),
                Some(unlocked_name),
                None,
            );
        }
    }

    impl AppDelegate {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = mtm.alloc::<Self>().set_ivars(());
            // SAFETY: Standard `NSObject` initialization on the main thread.
            unsafe { msg_send![super(this), init] }
        }
    }

    struct MenuBarTray {
        _status_item: Retained<NSStatusItem>,
        pause_item: Retained<NSMenuItem>,
        mute_item: Retained<NSMenuItem>,
    }

    impl MenuBarTray {
        fn new(mtm: MainThreadMarker, delegate: &AppDelegate) -> Option<Self> {
            let status_bar = NSStatusBar::systemStatusBar();
            let status_item = status_bar.statusItemWithLength(-1.0);
            if let Some(button) = status_item.button(mtm) {
                let data = NSData::with_bytes(LOGO_PNG);
                if let Some(image) = NSImage::initWithData(mtm.alloc::<NSImage>(), &data) {
                    image.setSize(NSSize::new(18.0, 18.0));
                    image.setTemplate(false);
                    button.setImage(Some(&image));
                } else {
                    button.setTitle(ns_string!("WF"));
                }
            }

            let menu = NSMenu::new(mtm);
            // SAFETY: Selectors match the methods defined on `AppDelegate` above.
            let open_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc::<NSMenuItem>(),
                    ns_string!("Open WallFrame"),
                    Some(sel!(openManager:)),
                    ns_string!(""),
                )
            };
            // SAFETY: Setting valid target implementing `openManager:`.
            unsafe { open_item.setTarget(Some(delegate)) };
            menu.addItem(&open_item);
            menu.addItem(&NSMenuItem::separatorItem(mtm));

            // SAFETY: Selector matches `togglePauseAction:` on `AppDelegate`.
            let pause_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc::<NSMenuItem>(),
                    ns_string!("Pause Wallpaper"),
                    Some(sel!(togglePauseAction:)),
                    ns_string!(""),
                )
            };
            // SAFETY: Setting valid target implementing `togglePauseAction:`.
            unsafe { pause_item.setTarget(Some(delegate)) };
            menu.addItem(&pause_item);

            // SAFETY: Selector matches `toggleMuteAction:` on `AppDelegate`.
            let mute_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc::<NSMenuItem>(),
                    ns_string!("Unmute Audio"),
                    Some(sel!(toggleMuteAction:)),
                    ns_string!(""),
                )
            };
            // SAFETY: Setting valid target implementing `toggleMuteAction:`.
            unsafe { mute_item.setTarget(Some(delegate)) };
            menu.addItem(&mute_item);
            menu.addItem(&NSMenuItem::separatorItem(mtm));

            // SAFETY: Selector matches `quitAction:` on `AppDelegate`.
            let quit_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc::<NSMenuItem>(),
                    ns_string!("Quit WallFrame"),
                    Some(sel!(quitAction:)),
                    ns_string!("q"),
                )
            };
            // SAFETY: Setting valid target implementing `quitAction:`.
            unsafe { quit_item.setTarget(Some(delegate)) };
            menu.addItem(&quit_item);

            status_item.setMenu(Some(&menu));
            Some(Self {
                _status_item: status_item,
                pause_item,
                mute_item,
            })
        }

        fn sync(&self, paused: bool, muted: bool) {
            self.pause_item.setTitle(if paused {
                ns_string!("Resume Wallpaper")
            } else {
                ns_string!("Pause Wallpaper")
            });
            self.mute_item.setTitle(if muted {
                ns_string!("Unmute Audio")
            } else {
                ns_string!("Mute Audio")
            });
        }
    }

    fn setup_app_menu(mtm: MainThreadMarker, app: &NSApplication, delegate: &AppDelegate) {
        let menubar = NSMenu::new(mtm);
        let app_menu_item = NSMenuItem::new(mtm);
        menubar.addItem(&app_menu_item);

        let app_menu = NSMenu::new(mtm);
        // SAFETY: `openManager:` is defined on `AppDelegate`.
        let open_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                ns_string!("Show Manager Window"),
                Some(sel!(openManager:)),
                ns_string!(""),
            )
        };
        // SAFETY: Setting valid target implementing `openManager:`.
        unsafe { open_item.setTarget(Some(delegate)) };
        app_menu.addItem(&open_item);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));

        // SAFETY: `performMiniaturize:` is a standard responder action.
        let min_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                ns_string!("Minimize"),
                Some(sel!(performMiniaturize:)),
                ns_string!("m"),
            )
        };
        app_menu.addItem(&min_item);

        // SAFETY: `performClose:` is a standard responder action.
        let close_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                ns_string!("Close Window"),
                Some(sel!(performClose:)),
                ns_string!("w"),
            )
        };
        app_menu.addItem(&close_item);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));

        // SAFETY: `quitAction:` is defined on `AppDelegate`.
        let quit_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                ns_string!("Quit frame-rust"),
                Some(sel!(quitAction:)),
                ns_string!("q"),
            )
        };
        // SAFETY: Setting valid target implementing `quitAction:`.
        unsafe { quit_item.setTarget(Some(delegate)) };
        app_menu.addItem(&quit_item);
        app_menu_item.setSubmenu(Some(&app_menu));
        app.setMainMenu(Some(&menubar));
    }

    pub fn run() {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("WallFrame must run on the main thread");
            std::process::exit(1);
        };

        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let delegate = AppDelegate::new(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // SAFETY: `NSAppearanceNameDarkAqua` is a valid static AppKit appearance constant.
        if let Some(dark) = unsafe { NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua) } {
            app.setAppearance(Some(&dark));
        }
        setup_app_menu(mtm, &app, &delegate);
        register_system_lifecycle_observers(&delegate);
        let tray = MenuBarTray::new(mtm, &delegate);

        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1120.0, 720.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        // SAFETY: Creating the main manager `NSWindow` on the main thread.
        let main_window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc::<NSWindow>(),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        main_window.setTitle(ns_string!("WallFrame"));
        main_window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            0.059, 0.067, 0.090, 1.0,
        )));
        main_window.center();
        // SAFETY: Lifetime managed by `Retained<NSWindow>`.
        unsafe {
            main_window.setReleasedWhenClosed(false);
        }

        let Some(content_view) = main_window.contentView() else {
            eprintln!("Failed to get main window contentView");
            std::process::exit(1);
        };
        let Some(nn_view) = NonNull::new(Retained::as_ptr(&content_view) as *mut c_void) else {
            eprintln!("Null contentView");
            std::process::exit(1);
        };
        let handle = ViewHandleWrapper { ns_view: nn_view };

        let saved = load_saved_state();
        let saved_index = Arc::new(Mutex::new(saved.saved_wallpapers.clone()));
        let state = Rc::new(RefCell::new(AppState {
            mtm,
            saved,
            paused: false,
            system_paused: false,
            last_error: None,
            last_notice: None,
            surfaces: Vec::new(),
            pending_cmds: Vec::new(),
            ui_webview: None,
            saved_index: Arc::clone(&saved_index),
        }));

        let ipc_state = Rc::clone(&state);
        let init_size = content_view.bounds().size;
        let initial_bounds = Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(init_size.width.max(1.0), init_size.height.max(1.0)).into(),
        };
        let ui_webview = WebViewBuilder::new()
            .with_bounds(initial_bounds)
            .with_background_color((15, 17, 23, 255))
            .with_devtools(cfg!(debug_assertions))
            .with_custom_protocol(UI_SCHEME.to_string(), move |_id, req| {
                serve_ui_request(&req, &saved_index)
            })
            .with_ipc_handler(move |req| {
                if let Ok(cmd) = serde_json::from_str::<UiCmd>(req.body()) {
                    ipc_state.borrow_mut().pending_cmds.push(cmd);
                }
            })
            .with_url(format!("{UI_SCHEME}://localhost/index.html"))
            .build_as_child(&handle)
            .expect("create WKWebView for manager UI");

        {
            let mut st = state.borrow_mut();
            st.ui_webview = Some(ui_webview);
            if let Some(path) = st.saved.active_path.clone() {
                st.apply_local_path(Path::new(&path));
            }
            st.push_state_to_ui();
        }

        main_window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        app.finishLaunching();

        let run_loop = NSRunLoop::mainRunLoop();
        let mut last_size = (init_size.width, init_size.height);
        let mut last_screens = snapshot_screens(mtm);
        loop {
            // SAFETY: Standard AppKit manual event pump draining queued NSEvents.
            unsafe {
                let distant_past = NSDate::distantPast();
                while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    objc2_app_kit::NSEventMask::Any,
                    Some(&distant_past),
                    NSDefaultRunLoopMode,
                    true,
                ) {
                    app.sendEvent(&event);
                }
            }
            app.updateWindows();

            let cur = content_view.bounds().size;
            if (cur.width - last_size.0).abs() > 0.5 || (cur.height - last_size.1).abs() > 0.5 {
                last_size = (cur.width, cur.height);
                if let Some(wv) = &state.borrow().ui_webview {
                    let _ = wv.set_bounds(Rect {
                        position: LogicalPosition::new(0.0, 0.0).into(),
                        size: LogicalSize::new(cur.width.max(1.0), cur.height.max(1.0)).into(),
                    });
                }
            }

            let cur_screens = snapshot_screens(mtm);
            if cur_screens != last_screens {
                last_screens = cur_screens;
                let mut st = state.borrow_mut();
                if let Some(p) = st.saved.active_path.clone() {
                    st.rebuild_desktop_surfaces(Path::new(&p));
                }
                st.push_state_to_ui();
            }

            state.borrow_mut().process_commands();

            let actions = TRAY_ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut()));
            let mut should_quit = false;
            for action in actions {
                match action {
                    TrayAction::ShowWindow => {
                        if main_window.isMiniaturized() {
                            main_window.deminiaturize(None);
                        }
                        main_window.makeKeyAndOrderFront(None);
                        #[allow(deprecated)]
                        app.activateIgnoringOtherApps(true);
                    }
                    TrayAction::TogglePause => {
                        let mut st = state.borrow_mut();
                        st.paused = !st.paused;
                        st.apply_effective_pause();
                        st.push_state_to_ui();
                    }
                    TrayAction::ToggleMute => {
                        let mut st = state.borrow_mut();
                        st.saved.muted = !st.saved.muted;
                        let m = st.saved.muted;
                        save_state(&st.saved);
                        for s in &mut st.surfaces {
                            s.view.set_muted(m);
                        }
                        st.push_state_to_ui();
                    }
                    TrayAction::SystemPause => {
                        let mut st = state.borrow_mut();
                        st.system_paused = true;
                        st.apply_effective_pause();
                        st.push_state_to_ui();
                    }
                    TrayAction::SystemResume => {
                        let mut st = state.borrow_mut();
                        st.system_paused = false;
                        st.apply_effective_pause();
                        st.push_state_to_ui();
                    }
                    TrayAction::Quit => {
                        should_quit = true;
                    }
                }
            }
            if let Some(t) = &tray {
                let st = state.borrow();
                t.sync(st.paused, st.saved.muted);
            }
            if should_quit {
                break;
            }

            let has_metal = {
                let mut st = state.borrow_mut();
                let is_paused = st.effective_paused();
                if !is_paused {
                    for s in &mut st.surfaces {
                        s.view.render_frame_if_metal();
                    }
                }
                st.has_metal_surfaces() && !is_paused
            };

            let sleep_sec = if has_metal { 0.033 } else { 0.05 };
            let tick_until = NSDate::dateWithTimeIntervalSinceNow(sleep_sec);
            // SAFETY: `NSDefaultRunLoopMode` is a valid static Foundation run-loop mode constant.
            run_loop.runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &tick_until);
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos_impl::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("frame-macos-app is only supported on macOS");
}
