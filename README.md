<p align="center">
  <img src="docs/banner.png" alt="HueInvert: flip the light, keep the colour" width="100%">
</p>

<p align="center">
  <a href="../../releases/latest"><img alt="Download for Mac" src="https://img.shields.io/badge/mac-.dmg-ff7ac6?style=for-the-badge&labelColor=1a1230"></a>
  <a href="../../releases/latest"><img alt="Download for Windows" src="https://img.shields.io/badge/windows-.exe-ff7ac6?style=for-the-badge&labelColor=1a1230"></a>
  <a href="../../releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/suhasrahul/HueInvert?style=for-the-badge&labelColor=1a1230&color=9cffb0&label=version"></a>
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-c4a7ff?style=for-the-badge&labelColor=1a1230&logo=apple&logoColor=white">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/windows-10%20%7C%2011-c4a7ff?style=for-the-badge&labelColor=1a1230">
  <img alt="Swift" src="https://img.shields.io/badge/swift-6-ffb36b?style=for-the-badge&labelColor=1a1230&logo=swift&logoColor=white">
  <img alt="Metal" src="https://img.shields.io/badge/GPU-metal-7fe0d0?style=for-the-badge&labelColor=1a1230">
  <img alt="Privacy" src="https://img.shields.io/badge/data%20collected-zero-9cffb0?style=for-the-badge&labelColor=1a1230">
  <img alt="MIT" src="https://img.shields.io/badge/license-MIT-f6eee3?style=for-the-badge&labelColor=1a1230">
</p>

```
  ☾  lo-fi beats to invert windows to  ☾
  ───────────────────────────────────────
  > select a window
  > press ctrl + I
  > white → black. red stays red. blue stays blue.
```

**HueInvert** is a tiny menu-bar (macOS) and system-tray (Windows) app that turns **one
window** dark, not your whole screen, while **keeping every colour's hue**. It's the
macOS and Windows take on Linux's *True Color Invert* GNOME extension.

The built-in *Invert Colors* (macOS) and *Color filters → Inverted* (Windows) flip
**everything**, system-wide, and turn your red error messages cyan and your blue links
orange. HueInvert flips **only the lightness**,
only where you want it.

<p align="center">
  <img src="docs/swatches.png" alt="Original vs classic invert vs HueInvert" width="100%">
</p>

---

### ☯ new in 2.0: pictures keep their colours

Photos and videos inside an inverted window now stay **exactly as they are**, while the
text, page and UI around them go dark. A dark-mode web page with a normal-looking sunset
photo, not a negative of it. It's on by default; switch it off with
**Keep Pictures Original** in the ◐ menu (macOS) or **Keep pictures original** in the tray
menu (Windows).

## ✦ why

```
 [ eyes ]  ──  bright white app at 2am  ──>  (×_×)
 [ eyes ]  ──  HueInvert'd                ──>  (˘ᵕ˘)
```

Plenty of apps still have no dark mode: old docs, PDFs, web views, internal tools,
that one Java app from 2009. HueInvert gives any of them a dark mode in one keystroke.

### ♿ built for accessibility

HueInvert is a **vision-comfort and accessibility tool**. It may help if you:

- are **light-sensitive** (photophobia), or bright screens trigger **migraines** or headaches
- have **low vision** and read light text on dark backgrounds more easily
- deal with **eye strain** from long sessions or late-night work
- need dark mode in **one** app without changing the whole system, and **still need colours
  to mean what they mean** (red = error, green = ok, blue = link)

> HueInvert is not a medical device. If light bothers your eyes a lot, see an eye-care
> professional. HueInvert just makes the screen gentler.

---

## ✦ install

### 🍺 macOS with Homebrew (easiest updates)

```bash
brew tap suhasrahul/hueinvert https://github.com/suhasrahul/HueInvert
brew trust suhasrahul/hueinvert          # Homebrew 7+: allow this third-party tap once
brew install --cask hueinvert

# later, to update:
brew upgrade --cask hueinvert
```

Releases are signed with HueInvert's own stable certificate, so the Screen Recording
permission **stays on across updates**. Grant it once. After an upgrade, open HueInvert again
from Applications (the upgrade quits the running copy).

### 🍎 macOS by hand

1. Grab **`HueInvert-x.y.z.dmg`** from [**Releases**](../../releases/latest).
2. Open it and drag **HueInvert** → **Applications**, then eject the disk image.
3. Launch it from Applications. A ◐ icon appears in your menu bar and the **setup guide** opens.

### ☾ the setup guide

A four-step, lo-fi onboarding walks you through everything: what it does, what happens
to your pixels (nothing), the one permission switch, and your first <kbd>ctrl</kbd> + <kbd>I</kbd>.

<table>
  <tr>
    <td><img src="docs/onboarding-welcome.png" alt="Welcome step"></td>
    <td><img src="docs/onboarding-privacy.png" alt="Privacy step"></td>
  </tr>
  <tr>
    <td><img src="docs/onboarding-permission.png" alt="Permission step"></td>
    <td><img src="docs/onboarding-tryit.png" alt="Try it step"></td>
  </tr>
</table>

Reopen it anytime: ◐ menu → **Welcome & Setup Guide…**

> **Switch is on in System Settings but nothing happens?**
> macOS ties the permission to the exact copy and build of an app, so a switch left over from
> an older copy can look "on" while this one is still blocked. In the guide's permission step,
> open **"Switch is already on but it still doesn't work?"** → **Reset permission & relaunch**.
> Also make sure you're running the copy in **/Applications**, not one inside the mounted DMG.

> **"HueInvert can't be opened because Apple cannot check it…"**
> The build isn't notarized yet (that needs a paid Apple Developer account). Either:
> - try to open it once, then go to **System Settings → Privacy & Security** and click **Open Anyway**, or
> - run `xattr -dr com.apple.quarantine /Applications/HueInvert.app` in Terminal.

Works on **Apple Silicon and Intel** (universal binary), on **macOS 14 Sonoma or later**.

### ⊞ windows with winget (easiest updates)

```powershell
winget install SuhasRahul.HueInvert

# later, to update (quit HueInvert from the tray first):
winget upgrade SuhasRahul.HueInvert
```

> The winget package is new; if `winget install` can't find it yet, Microsoft is still
> reviewing it. Use the download below meanwhile.

### ⊞ windows by hand

1. Grab **`HueInvert-x.y.z-windows-x64.exe`** (or `-arm64.exe` for Snapdragon / ARM PCs) from
   [**Releases**](../../releases/latest). A `.zip` of the same exe is there too.
2. Move it somewhere permanent, e.g. `%LOCALAPPDATA%\Programs\HueInvert\`.
3. Run it. A ◐ icon appears in the system tray (it may hide under the
   <kbd>^</kbd> arrow) and the setup guide opens.

**No permission to grant.** Windows lets an app capture a single window without asking,
so the Windows guide has three steps: welcome, privacy, try it.

> **"Windows protected your PC" (SmartScreen)?** The .exe isn't code-signed yet. Click
> **More info → Run anyway**.

Works on **Windows 10 version 2004 or later** and **Windows 11** (recommended), x64 and ARM64.

---

## ✦ usage

| macOS | Windows | does |
|---|---|---|
| <kbd>ctrl</kbd> + <kbd>I</kbd> | <kbd>win</kbd> + <kbd>shift</kbd> + <kbd>I</kbd> | toggle hue-preserving invert on the **frontmost window** |
| menu bar ◐ → *Restore All Windows* | tray ◐ → *Restore all windows* | un-invert everything |
| menu bar ◐ → *Welcome & Setup Guide…* | tray ◐ → *Welcome & setup guide…* | reopen onboarding |
| menu bar ◐ → *Keep Pictures Original* | tray ◐ → *Keep pictures original* | photos & video stay un-inverted (on by default) |
| | tray ◐ → *Launch at sign-in* | start with Windows |
| menu bar ◐ → *Quit* | tray ◐ → *Quit HueInvert* | bye |

On Windows the shortcut is <kbd>win</kbd> + <kbd>shift</kbd> + <kbd>I</kbd> because
<kbd>ctrl</kbd> + <kbd>I</kbd> means *italic* in Word, Outlook and most editors there.

Inverted windows stay inverted while you move them, resize them, switch Spaces or go
full-screen. Clicks and typing go straight through to the real window.

---

## ✦ privacy: zero data, zero network

```
 ┌──────────── your mac ────────────┐
 │  window pixels ─▶ GPU shader ─▶ 👀 │      🌐  internet
 │        (never saved, never sent)  │  ✕  ────────────
 └───────────────────────────────────┘
```

HueInvert needs the **Screen Recording** permission because **that's how macOS works**.
It's the only API Apple provides for an app to *see* another app's window. "Recording"
sounds scarier than it is here:

- 🔒 **No network code at all.** The app doesn't contain `URLSession`, sockets or any
  networking framework. Check for yourself: `grep -rn "URLSession\|Network" Sources/`
  returns nothing, and `otool -L` shows no network libraries.
- 💾 **Nothing is written to disk.** Each frame lives in GPU memory for a few
  milliseconds, gets inverted, goes on screen, and is gone.
- 🎯 **It captures only the window you chose**, not your whole screen.
- 🟣 macOS shows its own **screen-recording indicator** while a window is inverted, so you
  can always see when it's active.
- 📖 **Open source, small Swift codebase.** Every line is readable in an evening.

**On Windows** the story is the same, minus the permission prompt: Windows' own
`Windows.Graphics.Capture` API lets an app see one window without asking. The Windows build
has no networking code either (`grep -rn "Networking\|WinHttp\|socket" windows/src`
returns nothing), writes no files (its only state is two registry values under `HKCU`), and
on **Windows 10** draws a yellow border around a window while it's captured. **Windows 11**
lets HueInvert skip the border.

---

## ✦ how it works

```
 target window ──ScreenCaptureKit──▶ IOSurface ──Metal──▶ overlay window
   (real app)      (zero-copy, ≤120fps)          shader     (click-through,
                                                            stacked right above)
```

macOS doesn't let third-party apps put shaders on other apps' windows (GNOME extensions
can, because they run inside the compositor). So HueInvert **captures** the window,
**inverts** each frame on the GPU, and paints the result into a transparent,
click-through overlay that **follows** the window around in sync with the display's
refresh.

### on windows

```
 target window ──Windows.Graphics.Capture──▶ D3D11 texture ──HLSL──▶ overlay window
   (real app)      (GPU, zero-copy)                       shader   (click-through,
                                                                    stacked right above)
```

Same idea, Windows parts: `Windows.Graphics.Capture` hands each frame over as a GPU texture,
a Direct3D 11 pixel shader runs the identical maths, and a DirectComposition swap chain
paints it into a layered, click-through overlay that's **excluded from screen capture**
(`WDA_EXCLUDEFROMCAPTURE`), so it never shows up in screenshots or captures itself.
Instead of polling every frame, the overlay follows the window with **WinEvent hooks**
(move, resize, minimise, z-order, virtual-desktop changes), with a 4 Hz safety-net check.

### keeping pictures original

HueInvert only sees pixels, so it **detects** pictures. Every frame a GPU pass splits the
window into 4×4-pixel cells and classifies each from its 8×8 neighbourhood:

- **flat**: one colour (page background, panels)
- **text**: two colours plus anti-aliasing between them (pixels sit at the extremes and on the
  line between them)
- **photo-like**: lots of mid-tones and colours off that line

It also measures edge strength along every pixel row and column. On the CPU, photo cells are
grouped into regions. Only regions that are at least 64 px wide and tall, dense with photo
cells and nearly free of text count as pictures. Each side then snaps to the picture's real
border, to the exact pixel, even when the picture fades into a smooth sky. Rectangles stay
put through a dark scene in a video, so nothing flashes. The shader leaves those rectangles
alone. The whole pass costs about 2 ms per frame.

### the maths

A plain invert does `rgb → 1 − rgb`, which also rotates the hue by 180°. HueInvert
inverts **HSL lightness** only:

```glsl
float mx = max(r, max(g, b));
float mn = min(r, min(g, b));
rgb' = rgb + (1.0 - mx - mn);      // L → 1 − L, hue & saturation untouched
```

White ↔ black, greys mirror, and `#E5484D` red becomes a deeper red instead of teal.

### project layout

```
Sources/HueInvert/
├── AppDelegate.swift     menu bar + ctrl+I hotkey
├── InvertSession.swift   per-window capture stream + overlay tracking
├── InvertRenderer.swift  Metal pipeline + the hue-preserving shader
├── OverlayWindow.swift   transparent click-through window
├── WindowLocator.swift   CGWindowList helpers
└── HotKey.swift          Carbon global hotkey
windows/                  the Windows app (Rust)
├── src/app.rs            tray + win+shift+I hotkey + WinEvent routing
├── src/session.rs        per-window capture + overlay tracking
├── src/gpu.rs            D3D11 pipeline + the hue-preserving HLSL shader
├── src/onboarding.rs     the lo-fi setup guide (Direct2D)
├── src/tray.rs           ◐ tray icon + menu
└── src/settings.rs       HKCU flags (guide done, launch at sign-in)
scripts/
├── build-app.sh          universal .app bundle
├── make-dmg.sh           drag-to-install .dmg
├── install.sh            dev clean-install: one copy in /Applications + fresh permission
└── make-art.swift        draws the icon & these README images
```

---

## ✦ build from source

```bash
git clone https://github.com/suhasrahul/HueInvert.git
cd HueInvert
./scripts/build-app.sh      # → build/HueInvert.app (arm64 + x86_64)
./scripts/make-dmg.sh       # → build/HueInvert-2.0.0.dmg
./scripts/install.sh        # → clean install into /Applications + launch
```

Needs Xcode 16+ (Swift 6). Ad-hoc builds may ask for the Screen Recording permission
again after each rebuild. To avoid that, sign with a stable identity:
`SIGN_IDENTITY="Apple Development: …" ./scripts/build-app.sh`

### releasing

Bump the version in `Resources/Info.plist` and `windows/Cargo.toml`, commit, then push a tag:

```bash
git tag v2.0.2 && git push origin v2.0.2
```

`.github/workflows/release.yml` does the rest: the signed macOS `.dmg`, the Windows
x64/arm64 `.exe` + `.zip`, the GitHub release, the Homebrew cask bump, and (with a
`WINGET_TOKEN` secret) the winget update PR.

### windows

```powershell
cd windows
cargo build --release          # → target\release\HueInvert.exe
cargo test                     # shader compiles + invert maths
```

Needs [Rust](https://rustup.rs) and the MSVC build tools (Visual Studio Build Tools, "Desktop
development with C++"). Every push that touches `windows/` is also built for x64 and ARM64 by
GitHub Actions (`.github/workflows/windows.yml`), and tags attach the zips to the release.

---

## ✦ known quirks

- About **one frame of lag** when dragging a window or scrolling fast. It's capture-based,
  so the inverted copy always trails the real window by one frame.
- **DRM video** (Netflix, Apple TV+) captures as black, which is a macOS restriction.
  On Windows, protected video stays black too.
- **Windows:** clicking an inverted window that was behind another one can flash it bright
  for a frame while the overlay restacks above it.
- **Windows 10** shows a yellow capture border around inverted windows (Windows 11 doesn't).
- **Picture detection is a heuristic.** Small icons and flat diagrams invert on purpose. A
  photo-like gradient banner may stay un-inverted, and a picture with no clear border may
  keep a thin inverted strip at its edge. Toggle *Keep pictures original* off if a window
  looks wrong.
- Inversion is **per window** for now: new windows of the same app aren't auto-inverted yet.

## ✦ roadmap

- [ ] per-app rules: "always invert *this* app", including new windows
- [ ] strength slider (50% invert = soft dim)
- [x] keep pictures & video un-inverted (2.0)
- [x] onboarding + launch at login
- [ ] customisable shortcut
- [x] Homebrew cask (own tap) · [ ] notarized builds
- [x] Windows version
- [x] winget package · [ ] signed Windows builds

PRs and issues welcome. Grab a coffee, put on some lo-fi, and ship something cosy ☕

---

<p align="center">
  <sub>MIT © Suhas Rahul Sachidanandan · inspired by the GNOME <i>True Color Invert</i> extension</sub>
</p>
