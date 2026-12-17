# Pliw Hop

Cross-platform software KVM for sharing your mouse, keyboard, clipboard, and files across **macOS** and **Windows** over your local network.

## Features

- **Seamless Cursor & Keyboard Sharing:** Move your mouse or trackpad across screen edges to control another Mac or Windows PC on the same LAN.
- **LAN Auto-Discovery & PIN Pairing:** Automatically discovers nearby Pliw Hop devices via mDNS (`_pliwhop._tcp.local.`) and pairs with a 6-digit PIN.
- **Clipboard & Chunked File Transfer:** Sync clipboard text and transfer files with SHA-256 verification over LAN.
- **Minimal, Functional UI:** Built with Rust and Tauri v2 — clean interface with no flashy animations and bilingual (`en` / `th`) support.
- **Safety Controls:** Heartbeat timeout auto-release (`1.5s`) and emergency escape hotkey (`Ctrl + Alt + Esc`).

---

## Project Structure

```text
Pliw-Hop/
├── Cargo.toml                      # Rust workspace root
├── crates/
│   ├── pliw-hop-protocol/          # [Common] Binary wire protocol (Frame, Edge, Mouse/Key/File)
│   ├── pliw-hop-core/              # [Common] mDNS discovery, PIN pairing, edge state machine, TCP framing, chunked file transfer
│   └── pliw-hop-platform/          # [OS Layer] Shared traits + OS-specific backends via #[cfg(target_os)]
│       └── src/
│           ├── lib.rs              # PlatformBackend trait + ClipboardBridge
│           ├── macos/mod.rs        # CoreGraphics (CGEventPost, CGWarpMouseCursorPosition, TCC checks)
│           └── windows/mod.rs      # Win32 (SendInput, SetCursorPos, GetSystemMetrics)
├── src-tauri/                      # Tauri v2 shell, System Tray, IPC commands
└── src/                            # Minimal React + TypeScript UI (th/en)
```

---

## Setup & Installation (Windows 10/11)

### 1. Prerequisites
Install the following tools on Windows:
1. **Git:** https://git-scm.com/download/win
2. **Node.js (LTS v20+ or v22+):** https://nodejs.org/
3. **Rust toolchain (`rustup`):** https://rustup.rs/ (uses `x86_64-pc-windows-msvc`)
4. **Visual Studio C++ Build Tools:**
   - Install **Visual Studio Build Tools 2022** with the **"Desktop development with C++"** workload (required by `windows` crate & Tauri v2).
5. **WebView2 Runtime:** Pre-installed on Windows 11 (on Windows 10, install [Microsoft Edge WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)).

Quick install via `winget` (PowerShell):
```powershell
winget install Git.Git
winget install OpenJS.NodeJS.LTS
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools
```

### 2. Clone, Install, Test & Run
```powershell
git clone https://github.com/pakkawatkh/Pliw-Hop.git
cd Pliw-Hop
npm install
npm run build
cargo test --workspace
npm run tauri dev
```

### 3. Build Windows Installer (`.msi` / `.exe`)
```powershell
npm run tauri build
```
Output installers are generated in `target/release/bundle/msi/` and `target/release/bundle/nsis/`.

### 4. Windows Firewall Note
Allow **Pliw Hop** through Windows Defender Firewall on **Private networks** for:
- **TCP port `24816`** (input & file transport)
- **UDP port `5353`** (mDNS LAN discovery)

---

## Setup & Installation (macOS)

### 1. Prerequisites
- Xcode Command Line Tools (`xcode-select --install`)
- Node.js 20+
- Rust stable (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)

### 2. Install, Test & Run
```bash
npm install
npm run build
cargo test --workspace
npm run tauri dev
```

### 3. macOS Permissions
Grant both permissions in **System Settings → Privacy & Security**:
- **Accessibility**
- **Input Monitoring**
