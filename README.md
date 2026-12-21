<p align="center">
  <img src="docs/assets/wallframe-banner.png" alt="WallFrame — Live wallpapers for macOS" width="100%" />
</p>

<h1 align="center">WallFrame</h1>

<p align="center">
  Bring your macOS desktop to life with lightweight, smooth, native live wallpapers.<br />
  Videos, GIFs, images, HTML, Live2D models &amp; scenes — right behind your desktop icons.
</p>

<p align="center">
  <a href="https://github.com/one-DHia/WallFrame/releases/latest">
    <img src="https://img.shields.io/github/v/release/one-DHia/WallFrame?color=38bdf8&style=for-the-badge&label=Download" alt="Download latest release" />
  </a>
  <img src="https://img.shields.io/badge/macOS-13%2B%20Apple%20Silicon-111827?style=for-the-badge&logo=apple&logoColor=white" alt="macOS Apple Silicon" />
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Engine-Metal%20%2B%20DX12-f97316?style=for-the-badge&logo=rust&logoColor=white" alt="Rust, Metal and DX12" />
  <a href="LICENSE-MIT">
    <img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-34d399?style=for-the-badge" alt="License MIT / Apache-2.0" />
  </a>
</p>

---

## ✨ Download & Install (Simple Guide)

### macOS *(Apple Silicon: M1, M2, M3, M4… · macOS 13+)*
1. **Download** **`WallFrame-1.0.0-arm64.dmg`** from the **[Releases](https://github.com/one-DHia/WallFrame/releases/latest)** page.
2. **Open** the `.dmg` and **drag `WallFrame.app`** into your **`Applications`** folder.
3. **Launch `WallFrame`** from `Applications` or Spotlight.

> **First launch on macOS** *(normal without a paid Apple Developer account)*:
> Try opening `WallFrame` once → click **OK / Done** → open **System Settings → Privacy & Security** → click **Open Anyway**.
> Or run: `xattr -cr /Applications/WallFrame.app`

### Windows *(Windows 10 / 11 · x64)*
1. **Download** **`WallFrame-v1.0.0-win64-setup.msi`** from the **[Releases](https://github.com/one-DHia/WallFrame/releases/latest)** page.
2. **Double-click** the `.msi` file → **Next → Install → Finish**.
3. Everything is bundled inside — no extra DLLs or runtimes needed.

> **First launch on Windows** *(if SmartScreen appears)*: click **More info → Run anyway**.

---

## 🌟 Features

| Feature | Summary |
| --- | --- |
| 🎬 **Fullscreen Videos** | Plays `.mp4`, `.mov`, `.webm`, and `.mkv` files in a smooth loop with **no black bars** and **no Safari controls**. |
| 🖼️ **Images, GIFs &amp; Web** | Supports `.png`, `.jpg`, `.webp`, `.gif`, and interactive HTML/JS wallpapers. |
| 🎭 **Live2D &amp; Scenes (Metal)** | Native **Metal** GPU rendering for Live2D models (`.model3.json`) and Wallpaper Engine scenes (`.pkg` / `scene.json`). |
| 💾 **Saved Library** | Automatically remembers wallpapers you use with clean **thumbnails** (no cluttered file paths). |
| 🌙 **Background &amp; Menu Bar** | Close or minimize the window — your wallpaper keeps playing. Quick controls live in the macOS menu bar. |
| 🔒 **Lock Screen &amp; Sleep** | Automatically pauses when your Mac locks or sleeps, plus a **Set as Lock Screen** button. |
| 💤 **Native Screensaver** | Bundles **`WallFrame.saver`** (AVFoundation) to use your live wallpaper as a macOS screensaver. |
| 🚀 **Launch at Login** | One-click **Launch at Login** toggle built right in. |

### How to Use It
1. Click **Open File…** to pick a video, image, GIF, Live2D model, `.pkg` scene, or HTML wallpaper.
2. Adjust framing (**Cover** / **Contain** / **Stretch**), audio (**Mute / Unmute**), or pause.
3. Close the window — **WallFrame** stays quietly in your menu bar while your desktop stays animated.

---

## ❓ FAQ

- **Will WallFrame slow down my Mac?**
  No. The manager window is lightweight, video decoding is hardware-accelerated on Apple Silicon, and playback **automatically pauses** when your Mac locks or goes to sleep.
- **Are my files uploaded anywhere?**
  No. **WallFrame** runs **100% locally** on your Mac — no account, no cloud, no telemetry.
- **How do I fully quit WallFrame?**
  Click the **WallFrame** icon in the top-right menu bar → **Quit WallFrame**, or press **`Cmd + Q`**.
- **How do I uninstall?**
  Quit the app, delete `/Applications/WallFrame.app`, and optionally remove `~/Library/Application Support/WallFrame` and `~/Library/Screen Savers/WallFrame.saver`.

---

## 🛠️ Technical Guide (For Developers)

### macOS Architecture

```text
WallFrame/
├── crates/
│   ├── macos-app/          Native macOS app (AppKit NSWindow at kCGDesktopWindowLevel,
│   │   ├── src/main.rs     NSStatusItem, NSWorkspace/Lock observers, LaunchAgent, IPC)
│   │   ├── src/ui.html     Embedded dark UI (WKWebView via wallframeui://)
│   │   ├── assets/icon.png WallFrame app icon (512x512 -> AppIcon.icns)
│   │   └── screensaver/    WallFrame.saver (Objective-C, ScreenSaver + AVFoundation)
│   ├── render/             wgpu 31 renderer (Metal backend), naga GLSL->WGSL, Live2D, 2D/3D scenes
│   ├── web/                WKWebView host (wry) for HTML/JS & HTTP 206 media player
│   ├── pkg/                Clean-room .pkg, .tex (LZ4, BC1-3), and .mdl parsers
│   ├── scene/              project.json / scene.json models & macOS Steam discovery
│   ├── script/             rquickjs SceneScript sandbox
│   ├── audio/              CoreAudio playback (rodio) + non-Windows WASAPI/SMTC stubs
│   ├── video/              Dynamic libloading wrapper (libmpv.dylib / libmpv-2.dll)
│   ├── desktop-host/       Desktop embedding layer (Win32 + Unix/macOS stub)
│   └── tools/              CLI wallframe-tools / frame-tools (render-scene, shader-audit, etc.)
└── scripts/
    ├── build-macos-app.sh  Builds & ad-hoc signs WallFrame.app + WallFrame.saver
    └── build-macos-dmg.sh  Packages & verifies WallFrame-1.0.0-arm64.dmg (UDZO)
```

### Stack & Engineering Notes
- **Rust Edition 2024** (`rustc 1.100+`) with strict safety lints (`unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`).
- **AppKit (`objc2`)**: borderless desktop windows at `CGWindowLevelForKey(kCGDesktopWindowLevelKey)`, `CanJoinAllSpaces | Stationary | IgnoresCycle`, `ignoresMouseEvents = true`, multi-display support, and automatic display/resize tracking.
- **Metal GPU (`wgpu 31`)**: native **`metal`** backend powering `Live2DRenderer` (`mocari`) and `SceneRenderer` (multi-pass effects, particles, puppet warp, 3D `.mdl`).
- **Media (`WKWebView` + `AVFoundation`)**:
  - `MediaWallpaperView` serves local media with relative `src="/media"` over **HTTP `206 Partial Content`**, hides WebKit media controls, fills the display via `object-fit: cover`, and reliably loops on `ended`.
  - **`WallFrame.saver`** embeds the active wallpaper and `config.json` inside its own `Contents/Resources/` bundle (re-signed ad-hoc) so macOS's sandboxed `legacyScreenSaver` host always has read access without Desktop/TCC errors.
- **System Lifecycle**: `NSDistributedNotificationCenter` (`com.apple.screenIsLocked` / `screenIsUnlocked`) and `NSWorkspace` (sleep/wake/session) observers drive a dedicated `system_paused` state separate from manual pause.
- **Local Storage**: `~/Library/Application Support/WallFrame/` (`settings.json`, `thumbs/`, `lockscreen-*.png`).

### Building from Source (macOS Apple Silicon)

Prerequisites: Xcode Command Line Tools (`xcode-select --install`) and stable Rust (`rustup`).

```bash
# 1. Clone the repository
git clone https://github.com/one-DHia/WallFrame.git
cd WallFrame

# 2. Build release binaries (WallFrame + wallframe-tools)
cargo build --release -p frame-macos-app -p frame-tools

# 3. Build and sign WallFrame.app + WallFrame.saver
bash scripts/build-macos-app.sh

# 4. Package and verify the DMG
bash scripts/build-macos-dmg.sh
```

Outputs:
- `target/macos-bundle/WallFrame.app`
- `target/macos-bundle/WallFrame.saver`
- `target/macos-bundle/WallFrame-1.0.0-arm64.dmg`

### Local CI Checks
```bash
cargo fmt --all -- --check
cargo clippy -p frame-pkg -p frame-scene -p frame-audio -p frame-script \
  -p frame-video -p frame-web -p frame-render -p frame-desktop-host \
  -p frame-tools -p frame-macos-app -p xtask --all-targets -- -D warnings
cargo test -p frame-pkg -p frame-audio -p frame-script -p frame-video \
  -p frame-web -p frame-render -p frame-desktop-host -p frame-tools --lib
```

### Known Limitations
- **Architecture**: currently builds for **Apple Silicon (`arm64`)** only.
- **macOS Lock Screen**: Apple does not allow third-party apps to run live code on top of `loginwindow`. **WallFrame** automatically pauses during lock/sleep and offers **Set as Lock Screen** (high-resolution snapshot) plus the native **WallFrame.saver** video screensaver.
- **Wallpaper Engine scenes**: some complex shaders and embedded MP4 video textures (`video_tex`) still need a native AVFoundation backend.

---

## 📄 License & Credits

- **WallFrame** is dual-licensed under **[MIT](LICENSE-MIT)** or **[Apache-2.0](LICENSE-APACHE)**, at your option.
- Built on the open-source **`frame-rust`** engine (*Copyright (c) 2026 frame-rust Contributors*). The original upstream documentation is kept at [`docs/UPSTREAM_FRAME_RUST_README.md`](docs/UPSTREAM_FRAME_RUST_README.md).
- Third-party dependency notices: [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt).
- **WallFrame** is not affiliated with, endorsed by, or associated with Apple Inc., Valve Corporation, Wallpaper Engine, or Live2D Inc.
