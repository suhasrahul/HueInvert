<p align="center">
  <img src="docs/banner.png" alt="HueInvert: flip the light, keep the colour" width="100%">
</p>

<p align="center">
  <a href="../../releases/latest"><img alt="Download" src="https://img.shields.io/badge/download-.dmg-ff7ac6?style=for-the-badge&labelColor=1a1230"></a>
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-c4a7ff?style=for-the-badge&labelColor=1a1230&logo=apple&logoColor=white">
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

**HueInvert** is a tiny macOS menu-bar app that turns **one window** dark, not your whole
screen, while **keeping every colour's hue**. It's the macOS take on Linux's
*True Color Invert* GNOME extension.

macOS's built-in *Invert Colors* flips **everything**, system-wide, and turns your red
error messages cyan and your blue links orange. HueInvert flips **only the lightness**,
only where you want it.

<p align="center">
  <img src="docs/swatches.png" alt="Original vs classic invert vs HueInvert" width="100%">
</p>

---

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

---

## ✦ usage

| keys | does |
|---|---|
| <kbd>ctrl</kbd> + <kbd>I</kbd> | toggle hue-preserving invert on the **frontmost window** |
| menu bar ◐ → *Restore All Windows* | un-invert everything |
| menu bar ◐ → *Welcome & Setup Guide…* | reopen onboarding / fix permission |
| menu bar ◐ → *Quit* | bye |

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
./scripts/make-dmg.sh       # → build/HueInvert-0.2.0.dmg
./scripts/install.sh        # → clean install into /Applications + launch
```

Needs Xcode 16+ (Swift 6). Ad-hoc builds may ask for the Screen Recording permission
again after each rebuild. To avoid that, sign with a stable identity:
`SIGN_IDENTITY="Apple Development: …" ./scripts/build-app.sh`

---

## ✦ known quirks

- About **one frame of lag** when dragging a window or scrolling fast. It's capture-based,
  so the inverted copy always trails the real window by one frame.
- **DRM video** (Netflix, Apple TV+) captures as black, which is a macOS restriction.
- Inversion is **per window** for now: new windows of the same app aren't auto-inverted yet.

## ✦ roadmap

- [ ] per-app rules: "always invert *this* app", including new windows
- [ ] strength slider (50% invert = soft dim)
- [ ] keep images & video un-inverted (smart mode)
- [x] onboarding + launch at login
- [ ] customisable shortcut
- [ ] notarized builds + Homebrew cask

PRs and issues welcome. Grab a coffee, put on some lo-fi, and ship something cosy ☕

---

<p align="center">
  <sub>MIT © Suhas Rahul Sachidanandan · inspired by the GNOME <i>True Color Invert</i> extension</sub>
</p>
