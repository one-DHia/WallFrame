<p align="center">
  <img src="docs/assets/wallframe-banner.png" alt="WallFrame — Live wallpapers for macOS" width="100%" />
</p>

<h1 align="center">WallFrame</h1>

<p align="center">
  Donnez vie à votre bureau macOS avec des fonds d'écran animés légers, fluides et natifs.<br />
  Vidéos, GIFs, images, HTML, modèles Live2D &amp; scènes — directement derrière vos icônes.
</p>

<p align="center">
  <a href="https://github.com/one-DHia/WallFrame/releases/latest">
    <img src="https://img.shields.io/github/v/release/one-DHia/WallFrame?color=38bdf8&style=for-the-badge&label=T%C3%A9l%C3%A9charger" alt="Télécharger la dernière version" />
  </a>
  <img src="https://img.shields.io/badge/macOS-13%2B%20Apple%20Silicon-111827?style=for-the-badge&logo=apple&logoColor=white" alt="macOS Apple Silicon" />
  <img src="https://img.shields.io/badge/Moteur-Metal%20%2B%20Rust-f97316?style=for-the-badge&logo=rust&logoColor=white" alt="Rust et Metal" />
  <a href="LICENSE-MIT">
    <img src="https://img.shields.io/badge/Licence-MIT%20%2F%20Apache--2.0-34d399?style=for-the-badge" alt="Licence MIT / Apache-2.0" />
  </a>
</p>

---

## ✨ Téléchargement & Installation (Guide simple)

> **Prérequis :** Mac avec puce Apple Silicon (**M1, M2, M3, M4…**) et **macOS 13 (Ventura)** ou plus récent.

1. **Téléchargez** le fichier **`WallFrame-1.0.0-arm64.dmg`** depuis la page **[Releases](https://github.com/one-DHia/WallFrame/releases/latest)**.
2. **Ouvrez** le `.dmg` puis **glissez-déposez `WallFrame.app`** dans le dossier **`Applications`**.
3. **Lancez `WallFrame`** depuis `Applications` ou Spotlight.

### Première ouverture sur macOS *(normal sans compte Apple Developer)*
Comme **WallFrame** est gratuit et indépendant (non notarisé par Apple), macOS peut afficher une première alerte de sécurité (*« développeur non identifié »*). Ce n'est **pas** un virus :

- **Méthode simple :**
  1. Essayez d'ouvrir `WallFrame` une première fois, puis cliquez sur **OK / Terminé**.
  2. Ouvrez **Réglages Système → Confidentialité et sécurité**.
  3. Descendez jusqu'au message concernant `WallFrame` et cliquez sur **Ouvrir quand même**.
- **Ou en une commande Terminal :**
  ```bash
  xattr -cr /Applications/WallFrame.app
  ```

---

## 🌟 Ce que WallFrame peut faire

| Fonction | En bref |
| --- | --- |
| 🎬 **Vidéos plein écran** | Lit vos fichiers `.mp4`, `.mov`, `.webm`, `.mkv` en boucle fluide, **sans barres noires** et **sans contrôles Safari**. |
| 🖼️ **Images, GIFs &amp; Web** | Supporte `.png`, `.jpg`, `.webp`, `.gif` et les fonds d'écran HTML/JS interactifs. |
| 🎭 **Live2D &amp; Scènes (Metal)** | Rendu natif GPU **Metal** pour les modèles Live2D (`.model3.json`) et scènes Wallpaper Engine (`.pkg` / `scene.json`). |
| 💾 **Historique sauvegardé** | Garde automatiquement vos fonds d'écran utilisés avec leurs **miniatures** (aucun chemin de fichier encombrant). |
| 🌙 **Arrière-plan &amp; barre de menus** | Fermez ou réduisez la fenêtre : le fond d'écran continue de tourner. Contrôle rapide depuis la barre de menus macOS. |
| 🔒 **Verrouillage &amp; veille** | Pause/reprise automatique quand le Mac se verrouille ou se met en veille + bouton **Set as Lock Screen**. |
| 💤 **Économiseur d'écran natif** | Inclut **`WallFrame.saver`** (AVFoundation) pour jouer votre fond d'écran animé comme économiseur macOS. |
| 🚀 **Lancement au démarrage** | Option **Launch at Login** intégrée en un clic. |

### Comment l'utiliser ?
1. Cliquez sur **Open File…** pour choisir une vidéo, image, GIF, modèle Live2D, scène `.pkg` ou fichier HTML.
2. Ajustez le cadrage (**Cover** / **Contain** / **Stretch**), le son (**Mute / Unmute**) ou la pause.
3. Fermez la fenêtre : **WallFrame** reste discret dans votre barre de menus pendant que votre bureau reste animé.

---

## ❓ Questions fréquentes

- **Est-ce que WallFrame ralentit mon Mac ?**
  Non. La fenêtre du gestionnaire est légère, les vidéos sont décodées par le matériel Apple Silicon, et l'app se met **automatiquement en pause** dès que vous verrouillez ou mettez en veille votre Mac.
- **Mes fichiers vidéo sont-ils envoyés sur Internet ?**
  Non. **WallFrame** fonctionne **100 % en local** sur votre Mac, sans compte et sans télémétrie.
- **Comment quitter complètement WallFrame ?**
  Cliquez sur l'icône **WallFrame** dans la barre de menus (en haut à droite) → **Quit WallFrame**, ou appuyez sur **`Cmd + Q`**.
- **Comment désinstaller ?**
  Quittez l'app, supprimez `/Applications/WallFrame.app`, puis (optionnel) `~/Library/Application Support/WallFrame` et `~/Library/Screen Savers/WallFrame.saver`.

---

## 🛠️ Section Technique (Développeurs)

### Architecture macOS

```text
WallFrame/
├── crates/
│   ├── macos-app/          App native macOS (AppKit NSWindow kCGDesktopWindowLevel,
│   │   ├── src/main.rs     NSStatusItem, NSWorkspace/Lock observers, LaunchAgent, IPC)
│   │   ├── src/ui.html     Interface dark native embarquée (WKWebView via wallframeui://)
│   │   ├── assets/icon.png Icône WallFrame (512x512 -> AppIcon.icns)
│   │   └── screensaver/    WallFrame.saver (Objective-C, ScreenSaver + AVFoundation)
│   ├── render/             Moteur wgpu 31 (backend Metal), naga GLSL->WGSL, Live2D, scènes 2D/3D
│   ├── web/                WKWebView (wry) pour fonds HTML/JS & lecteur média HTTP 206
│   ├── pkg/                Parseurs clean-room .pkg, .tex (LZ4, BC1-3), .mdl
│   ├── scene/              Modèles project.json / scene.json & détection Steam macOS
│   ├── script/             Sandbox rquickjs SceneScript
│   ├── audio/              Lecture audio CoreAudio (rodio) + stubs WASAPI/SMTC non-Windows
│   ├── video/              Wrapper dynamique libloading (libmpv.dylib / libmpv-2.dll)
│   ├── desktop-host/       Backend bureau (Win32 + stub Unix/macOS)
│   └── tools/              CLI wallframe-tools / frame-tools (render-scene, shader-audit, etc.)
└── scripts/
    ├── build-macos-app.sh  Compile & signe WallFrame.app + WallFrame.saver
    └── build-macos-dmg.sh  Génère & vérifie WallFrame-1.0.0-arm64.dmg (UDZO)
```

### Stack & Choix d'ingénierie
- **Rust Edition 2024** (`rustc 1.100+`), lints stricts (`unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`).
- **AppKit (`objc2`)** : fenêtres bureau sans bordure au niveau `CGWindowLevelForKey(kCGDesktopWindowLevelKey)`, `CanJoinAllSpaces | Stationary | IgnoresCycle`, `ignoresMouseEvents = true`, support multi-écrans et redimensionnement dynamique.
- **Rendu GPU Metal (`wgpu 31`)** : backend **`metal`** activé sur macOS pour `Live2DRenderer` (`mocari`) et `SceneRenderer` (multi-pass effects, particules, puppet warp, 3D `.mdl`).
- **Médias (`WKWebView` + `AVFoundation`)** :
  - Lecteur bureau `MediaWallpaperView` utilisant le schéma relatif `src="/media"` en **HTTP `206 Partial Content`**, contrôles WebKit désactivés, `object-fit: cover` plein écran et boucle fiable sur événement `ended`.
  - Économiseur **`WallFrame.saver`** auto-contenu (média et `config.json` copiés dans `Contents/Resources/` + re-signature) pour contourner proprement le bac à sable de `legacyScreenSaver` sur macOS récent.
- **Cycle de vie système** : observateurs `NSDistributedNotificationCenter` (`com.apple.screenIsLocked` / `screenIsUnlocked`) et `NSWorkspace` (veille/réveil/session) pilotant un état `system_paused` indépendant de la pause manuelle.
- **Stockage local** : `~/Library/Application Support/WallFrame/` (`settings.json`, `thumbs/`, `lockscreen-*.png`).

### Compiler depuis les sources (macOS Apple Silicon)

Prérequis : Xcode Command Line Tools (`xcode-select --install`) et Rust stable (`rustup`).

```bash
# 1. Cloner le dépôt
git clone https://github.com/one-DHia/WallFrame.git
cd WallFrame

# 2. Compiler les binaires release (WallFrame + wallframe-tools)
cargo build --release -p frame-macos-app -p frame-tools

# 3. Construire et signer WallFrame.app + WallFrame.saver
bash scripts/build-macos-app.sh

# 4. Générer et vérifier le DMG
bash scripts/build-macos-dmg.sh
```

Les sorties sont générées dans :
- `target/macos-bundle/WallFrame.app`
- `target/macos-bundle/WallFrame.saver`
- `target/macos-bundle/WallFrame-1.0.0-arm64.dmg`

### Vérifications CI locales
```bash
cargo fmt --all -- --check
cargo clippy -p frame-pkg -p frame-scene -p frame-audio -p frame-script \
  -p frame-video -p frame-web -p frame-render -p frame-desktop-host \
  -p frame-tools -p frame-macos-app -p xtask --all-targets -- -D warnings
cargo test -p frame-pkg -p frame-audio -p frame-script -p frame-video \
  -p frame-web -p frame-render -p frame-desktop-host -p frame-tools --lib
```

### Limites connues
- **Architecture** : build ciblant actuellement **Apple Silicon (`arm64`)** uniquement.
- **Écran de verrouillage Apple** : macOS interdit l'exécution d'apps tierces *en direct* sur l'écran de saisie du mot de passe (`loginwindow`). **WallFrame** met donc la lecture en pause pendant le verrouillage et propose **Set as Lock Screen** (image haute résolution) + **WallFrame.saver** (économiseur vidéo natif).
- **Scènes Wallpaper Engine** : certains shaders ou textures vidéo MP4 intégrées (`video_tex`) nécessitent encore un backend AVFoundation natif.

---

## 📄 Licences & Crédits

- **WallFrame** est distribué sous double licence **[MIT](LICENSE-MIT)** ou **[Apache-2.0](LICENSE-APACHE)**, au choix.
- Basé sur le moteur open-source **`frame-rust`** (*Copyright (c) 2026 frame-rust Contributors*). La documentation amont d'origine est conservée dans [`docs/UPSTREAM_FRAME_RUST_README.md`](docs/UPSTREAM_FRAME_RUST_README.md).
- Notices des bibliothèques tierces : [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt).
- **WallFrame** n'est affilié à, ni approuvé par, Apple Inc., Valve Corporation, Wallpaper Engine ou Live2D Inc.
