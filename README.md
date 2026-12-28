# exam-forge

exam-forge is an offline desktop app that turns exam files written in the
Exam Forge Format (EFF, see `docs/TEMPLATE_SPEC.md`) into interactive
practice exams.

## Layout

- `crates/eff` — pure parser library for EFF v1 (no GUI, no network).
- `crates/exam-forge-app` — the desktop app (egui/eframe), binary name
  `exam-forge`. It keeps its exam library in `library.sqlite3` in the
  platform data folder (shown under Settings in the app).
- `tests/fixtures` — valid and invalid EFF files used by the parser tests.
- `docs/examples` — complete example exams.

## Download & install

Go to the repository's **Releases** page, open the newest `v*` release and
download the archive for your system:

| System | Archive |
|---|---|
| Windows (64-bit) | `exam-forge-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| macOS, Apple Silicon (M1 and newer) | `exam-forge-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `exam-forge-vX.Y.Z-x86_64-apple-darwin.tar.gz` |
| Linux (64-bit) | `exam-forge-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |

The app is not code-signed yet, so your system may warn you the first time
you start it.

### Windows

1. Right-click the `.zip` file and choose **Extract All…**.
2. Windows extracts into a folder named after the zip. Inside it, open the
   `exam-forge-vX.Y.Z-x86_64-pc-windows-msvc` folder and run
   `exam-forge.exe`.
3. If Windows SmartScreen says "Windows protected your PC", click
   **More info** → **Run anyway**.

### macOS

Pick `aarch64` for Apple Silicon Macs or `x86_64` for Intel Macs
( → About This Mac shows which chip you have).

The archive extracts to a single `exam-forge-vX.Y.Z-<target>` folder that
contains the app:

```bash
tar xzf exam-forge-vX.Y.Z-aarch64-apple-darwin.tar.gz
cd exam-forge-vX.Y.Z-aarch64-apple-darwin
./exam-forge
```

If Gatekeeper blocks the app because it is from an unidentified developer,
do one of the following:

- On macOS 14 (Sonoma) or older: right-click (or Control-click)
  `exam-forge` in Finder and choose **Open**.
- On macOS 15 (Sequoia) or newer: try to open it once, then go to
  **System Settings → Privacy & Security** and click **Open Anyway**.
- Or remove the quarantine flag in Terminal:
  `xattr -d com.apple.quarantine ./exam-forge`

### Linux

The archive extracts to a single `exam-forge-vX.Y.Z-x86_64-unknown-linux-gnu`
folder that contains the app:

```bash
tar xzf exam-forge-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz
cd exam-forge-vX.Y.Z-x86_64-unknown-linux-gnu
chmod +x exam-forge
./exam-forge
```

The app needs a desktop session (X11 or Wayland) with OpenGL. Normal desktop
installs already have everything; on minimal systems install
`libxkbcommon-x11-0 libgl1 libegl1` (Debian/Ubuntu package names).

### Verify the download (optional)

Each archive has a matching `.sha256` file:

```bash
sha256sum -c exam-forge-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256   # Linux
shasum -a 256 -c exam-forge-vX.Y.Z-aarch64-apple-darwin.tar.gz.sha256   # macOS
```

On Windows, run this in PowerShell in the download folder; it prints `True`
if the file is intact:

```powershell
(Get-FileHash .\exam-forge-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256).Hash.ToLower() -eq (Get-Content .\exam-forge-vX.Y.Z-x86_64-pc-windows-msvc.zip.sha256).Split(' ')[0]
```

## Build from source

1. Install Rust with [rustup](https://rustup.rs). Rust 1.97 or newer is
   required.
2. Clone and build:

   ```bash
   git clone https://github.com/domantas-tech/exam-forge.git
   cd exam-forge
   cargo build --release -p exam-forge-app
   ```

   The app is then at `target/release/exam-forge` (`exam-forge.exe` on
   Windows). To build and start it in one step: `cargo run -p exam-forge-app`.

On Linux the build itself needs only a C toolchain; the windowing and OpenGL
libraries are loaded when the app starts. If the build or the app reports
missing libraries, install these packages:

```bash
# Debian / Ubuntu
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 \
  libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
  libgl1-mesa-dev libegl1-mesa-dev

# Fedora
sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11 \
  wayland-devel libX11-devel libXcursor-devel libXrandr-devel libXi-devel \
  mesa-libGL-devel mesa-libEGL-devel
```

## Build & test

Requires Rust 1.97 or newer.

```bash
cargo build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Releasing (maintainers)

Raise `version` in `crates/exam-forge-app/Cargo.toml` (and run `cargo build`
so `Cargo.lock` follows) in a normal pull request. When it is merged into
`main`, the release workflow sees that the version has no `vX.Y.Z` tag yet,
builds the app for Windows, macOS (Apple Silicon and Intel) and Linux, and
publishes a GitHub release with the archives, checksums and tag. If any build
fails, nothing is published. Merges that keep the version release nothing.

Pushing a `vX.Y.Z` tag by hand also works; it must match the app version.
Running the workflow manually only makes test builds.
