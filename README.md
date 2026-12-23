<p align="center">
  <img src="assets/icons/backfox.svg" width="96" height="96" alt="BackFox icon" />
</p>

<h1 align="center">BackFox</h1>

<p align="center">
  A lightweight, cross-platform Git repository backup utility built with Rust and GPUI.<br/>
  Quietly discovers, mirrors, archives, verifies, and optionally scans your repositories without getting in your way.
</p>

<p align="center">
  <img alt="Platforms" src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-18181b?style=flat-square" />
  <img alt="Built with Rust & GPUI" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-f97316?style=flat-square" />
  <img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPLv3-10b981?style=flat-square" />
</p>

---

## Features

- **Self-Hosted GitLab Mirroring**
  - Mirror repositories from **GitHub**, **GitLab**, **Bitbucket**, **third-party Git hosts**, or **local-only** directories to your own self-hosted GitLab instance.
  - Preserves full commit history, branches (`refs/heads/*`), and tags (`refs/tags/*`) via an incremental local bare mirror cache.
  - Auto-creates target projects in your configured GitLab namespace/group.
  - **Pre-push up-to-date check:** inspects remote refs before pushing and skips redundant pushes when all branch and tag SHAs already match.
  - **SHA-for-SHA verification:** confirms every pushed branch and tag matches on the remote.

- **Independent Local Source Backups**
  - Exports clean source snapshots without `.git`, build artifacts (`target/`, `node_modules/`, `dist/`, `.next/`, `build/`, etc.), caches, or custom glob exclusions.
  - Supports **`.tar.gz`** (default), **`.zip`**, and **plain directory** formats.
  - Incremental BLAKE3 manifest tracking skips unchanged repositories and verifies archive integrity.
  - Works seamlessly for both local checkouts and remote-URL-only repositories.

- **Optional, Privacy-First Security Scanning**
  - Modular integrations with **[Trivy](https://trivy.dev)** (dependency CVEs & secrets), **[ScanRepo](https://scanrepo.dev)** (malware, credential-stealer & supply-chain checks for public GitHub/Bitbucket repos), and a built-in 100% offline **Local Heuristics** scanner.
  - **Zero source uploads:** local repository files never leave your machine. Outbound network lookups (Trivy vulnerability DB updates & private `--no-publish` ScanRepo checks) are enabled by default and can be toggled off at any time for fully offline mode.
  - Partial scan preservation: if one scanner is rate-limited or unavailable, completed scanners' findings and metrics are preserved.

- **Automation, Pacing & Reliability**
  - Configurable automatic backup schedules (`15m`, `Hourly`, `Every 6h`, `Daily`, `Weekly`, or per-repository overrides) backed by a low-idle deadline scheduler.
  - Optional source-provider authentication (**GitHub PAT** for 5,000 req/hr & private repos; **GitLab.com PAT**) with live rate-limit quota inspection.
  - Configurable rate-limit retry delay (default `60s`), max retries, and inter-repository batch pacing.
  - Real-time activity progress with instant cancellation, clear actionable error reporting, and collapsible per-project security findings.

- **Native Dark Glass UI**
  - Hardware-accelerated GPUI interface with subtle frosted translucency, minimal visual clutter, keyboard-friendly inputs, and low idle CPU/memory usage.

---

## Why GitLab instead of other alternatives?

Because fox. 

*(GitLab's mascot is actually a tanuki but we can look the other way)*

---

## Security & Credential Storage

BackFox never writes Personal Access Tokens to `config.toml`, `.git/config`, log files, or process command-line arguments:

| Platform | Credential Store |
|---|---|
| **macOS** | macOS Keychain (`security-framework`) |
| **Windows** | Windows Credential Manager (DPAPI-encrypted per-user vault) |
| **Linux** | FreeDesktop Secret Service over D-Bus (`gnome-keyring`, `KWallet`, `KeePassXC`) |

Git credentials are injected per-invocation via origin-scoped `GIT_CONFIG_COUNT` environment variables, and all error messages are scrubbed before display or logging.

---

## Prerequisites

- **Git** (`git` on `PATH`)
- *(Optional)* **[Trivy](https://trivy.dev)** for local dependency CVE and secret scanning (`brew install trivy` / OS package manager)
- *(Optional)* **Node.js ≥ 18** + **[ScanRepo](https://scanrepo.dev)** (`npm install -g scanrepo`) for public GitHub/Bitbucket supply-chain checks

---

## Building from Source

Requires Rust (`1.85+`, Edition 2024).

### macOS

```bash
cargo build --release --bin backfox
```

Run directly:

```bash
cargo run --release --bin backfox
```

### Linux (Ubuntu / Debian)

Install GPUI desktop build headers:

```bash
sudo apt-get update && sudo apt-get install -y \
  pkg-config cmake clang \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libvulkan-dev libdbus-1-dev
```

Build:

```bash
cargo build --release --bin backfox
```

### Windows (MSVC)

Requires the Rust MSVC toolchain and Windows SDK (for Direct3D 11 shader compilation via `fxc.exe`):

```powershell
cargo build --release --bin backfox
```

The release build automatically embeds the BackFox application icon (`assets/icons/backfox.ico`), PE version metadata, and the Windows GUI subsystem flag (no extra console window).

---

## Packaging & Releases

Automated native release builds for all three platforms are configured in `.github/workflows/release.yml`:

- **macOS (`aarch64-apple-darwin`):** signed `BackFox.app` bundle with `BackFox.icns` (`BackFox-macos-arm64.zip`)
- **Linux (`x86_64-unknown-linux-gnu`):** desktop bundle with `backfox`, `backfox.desktop`, hicolor icons, and `install.sh` (`BackFox-linux-x86_64.tar.gz`)
- **Windows (`x86_64-pc-windows-msvc`):** standalone `BackFox.exe` with embedded icon (`BackFox-windows-x86_64.zip`)

Push a version tag to trigger a release build:

```bash
git tag v0.1.0
git push origin v0.1.0
```

---

## Workspace Structure

```text
BackFox/
├── crates/
│   ├── backfox-core/   # Async backup engine, Git mirroring, GitLab API, local archives,
│   │                   # discovery, scheduler, OS keyring, modular security scanners
│   └── backfox-app/    # GPUI desktop UI, themes, reusable glass components, views
├── assets/
│   ├── icons/          # Vector fox icon + generated .icns, .ico, .png
│   └── packaging/      # macOS Info.plist & Linux FreeDesktop .desktop entry
└── .github/workflows/  # CI checks & cross-platform release packaging
```

## Running Tests

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## License

BackFox is licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full text.
