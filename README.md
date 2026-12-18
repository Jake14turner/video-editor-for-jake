# Lit Studio — desktop build (v0.14.1)


This is a random app im building for personal use try it out

This folder is a complete Tauri 2 desktop project. It wraps the exact app you've
been testing in the browser (the "Lit Studio preview" artifact) as a real
Windows desktop app, icon and all. The whole editor — timeline, 3D preview,
color page, everything — runs as plain HTML/CSS/JS in `dist/`; the Rust side
(`src-tauri/`) is just the window shell. There is nothing to port or keep in
sync by hand: `dist/index.html` *is* the app.

Video, audio, and three.js (used for the 3D preview) are all included locally
in `dist/vendor/`, so the built app works fully offline — no internet
connection needed to run it, only to compile it the first time (so Rust's
package registry and npm can download the Tauri toolchain itself).

## 1. Install the prerequisites (one-time)

1. **Rust** — https://rustup.rs
   Download and run `rustup-init.exe`, keep the default options.
2. **Node.js** (LTS) — https://nodejs.org
   Just use the Windows installer defaults.
3. **Microsoft C++ Build Tools** — https://visualstudio.microsoft.com/visual-cpp-build-tools/
   Run the installer, check **"Desktop development with C++"**, install.
   (Required for Rust to link on Windows.)
4. **WebView2 Runtime** — almost certainly already on your machine if you're on
   Windows 10 or 11. If `npm run tauri build` complains about it, grab it here:
   https://developer.microsoft.com/microsoft-edge/webview2/

Restart your terminal (or your computer) after installing Rust and the C++
Build Tools so their paths are picked up.

## 2. Build it

Open a terminal (PowerShell or Command Prompt) in this folder
(the one with this README) and run:

```
npm install
npm run tauri build
```

The first build will take a few minutes (Rust compiles everything from
scratch). When it's done, your `.exe` installers are here:

```
src-tauri\target\release\bundle\nsis\Lit Studio_0.14.1_x64-setup.exe
src-tauri\target\release\bundle\msi\Lit Studio_0.14.1_x64_en-US.msi
```

Run either one to install Lit Studio like any other Windows app (Start Menu
shortcut, uninstaller, the works). There's also a raw, no-installer `.exe` at:

```
src-tauri\target\release\lit-studio.exe
```

## 3. Try it without building an installer (optional)

To just open a window and try it, without producing an .exe:

```
npm run tauri dev
```

## Notes

- This project is at **v0.14.1** — everything through the lamp, the 3D desk
  scene, locking, transitions, the color page, all of it.
- For every new build I send you, drop it in its own version folder in
  `Claude thing\` as usual, and re-run `npm install && npm run tauri build`
  in that new folder (fast after the first time — Rust caches most of the
  compile).
- If you'd rather not rebuild by hand every time, tell me — once this
  conversation is linked to your computer I can place new builds in
  `Claude thing\` directly and optionally even run the build for you.
