# ap51-flash GUI

A small Rust wrapper for [ap51-flash](https://github.com/ap51-flash/ap51-flash), using egui/eframe on Windows and Linux. A single crate with platform-specific implementations in separate module files.

## Usage

1. Place the appropriate ap51-flash binary next to the GUI: `ap51-flash.exe` on Windows or `ap51-flash` on Linux. A single versioned upstream binary with the `ap51-flash-` prefix is also recognized. Checksum and signature files are not treated as binaries.
2. On Windows, install Npcap and start the GUI **as administrator**. On Linux, start the GUI **with root privileges** and make sure the CLI is executable (`chmod +x ap51-flash`).
3. Select an adapter, enter the target MAC address as `AA:BB:CC:DD:EE:FF`, and select an image.
4. Click **Start**, then power on the target device or enter its device-specific recovery mode.
5. Check progress and the flash result yourself in the CLI output.
6. **Stop** terminates the CLI process after confirmation. **Next device** then clears and focuses the MAC input; the adapter and image remain selected.

The GUI **does not analyze flash log messages**. "CLI running", "CLI stopped", and the exit code describe only the local process. They do not confirm successful flashing. ap51-flash normally keeps running after flashing a device. The image file extension alone does not confirm the correct format or compatibility with the device.

On Linux, Stop first sends SIGTERM; after two seconds, termination is forced if necessary. On Windows, the process is terminated directly using TerminateProcess. Stopping the local process does not control a write operation already in progress on the router. Avoid interrupting a transfer or flash operation, and do not disconnect power while flashing. Closing the window while the CLI is running also requires confirmation and waits for the process to exit.

## Prerequisites and output

- Privileges are checked before the main window opens. If privileges are missing, a message is shown and startup is aborted. Privileges are not elevated automatically.
- The initial Linux version accepts root or both effective process capabilities `CAP_NET_RAW` and `CAP_NET_ADMIN`. File capabilities set only on the CLI are not yet considered by the startup check. The capabilities must remain effective when starting the CLI; root is the recommended option for this version.
- The CLI path, executable permissions, and loadable CLI dependencies are checked using `-v` and `-h`. Successful adapter enumeration also checks the Pcap runtime on Windows. Passing this check does not guarantee exclusive access to the selected adapter; access errors at startup appear in the output. No drivers are installed and no network settings are changed.
- On Linux, the native CLI uses raw sockets and does not require an additional Pcap driver. The GUI requires a graphical session with OpenGL and either an XDG Desktop Portal with a suitable backend or Zenity for file dialogs. When running as root, the display and dialog services must be accessible to the process; this depends on the desktop and launch method. Use the desktop's supported method for launching applications as root where possible.
- The adapter list is read from the help text on stderr. The name or GUID is passed to the CLI to avoid changing adapter numbers; availability is checked again immediately before starting. Wi-Fi and virtual adapters may also appear if listed by the CLI: select the wired Ethernet adapter.
- stdout and stderr are read in the background without interpreting flash status, including output without a trailing newline. Ordering between the two separate streams is not guaranteed. The output view displays text, not a terminal emulator; invalid UTF-8 is displayed using replacement characters.
- The output view retains the latest 2 MiB. A notice appears if older output is discarded. Copy and Save export this buffer. Starting a new process clears the previous output.
- The last adapter and image directory are remembered using eframe's local configuration storage; the target MAC address is not saved.
- Device and image compatibility is still checked by ap51-flash. File paths are passed as individual process arguments without using a shell.
- Application text, documentation, and code comments are in English. Native dialog controls and operating system error details follow the system language; CLI output is displayed as received.

## Development and builds

Rust 1.95 or newer and a working linker are required.

```text
cargo run
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
cargo build --locked --release
```

When using `cargo run`, place the CLI next to the development binary in `target/debug/`. For portable distribution, copy the GUI from `target/release/` and the appropriate CLI into the same directory. ap51-flash and Npcap are not bundled or downloaded automatically. Any required runtime DLLs depend on the Windows toolchain used; the CI build uses MSVC.

Linux build dependencies on Debian/Ubuntu include `build-essential`, `pkg-config`, `libxkbcommon-dev`, `libwayland-dev`, and `libgl1-mesa-dev`. CI builds and tests natively on Windows and Linux; graphical testing with real hardware is also required.

The process tests compile `tests/fixtures/ap51-flash.rs` into a temporary fake CLI using `rustc`. They require neither administrator privileges nor Npcap or a router. The fake CLI lists an adapter, writes to stdout/stderr, and keeps running until stopped.

## Release builds on GitHub

The **Release builds** workflow builds and tests two 64-bit targets:

| Platform | Target | Package |
| --- | --- | --- |
| Linux | `x86_64-unknown-linux-gnu` | `.tar.gz` |
| Windows | `x86_64-pc-windows-msvc` | `.zip` |

Each package contains the GUI executable and this README, with a separate SHA-256 checksum file. The Linux archive preserves the executable permission. ap51-flash and Npcap are not included.

- **Manual build:** Open **Actions → Release builds → Run workflow**, select a branch or tag, and start the workflow. Download the packages from the completed run's **Artifacts** section. Manual runs do not create or modify a GitHub Release.
- **GitHub Release:** Publish a release or pre-release to build its tagged commit. Once both platform builds and tests succeed, the archives and checksum files are attached to that release. Saving a draft does not trigger a build. Re-running the workflow replaces files with the same names on that release.
- The workflow file must be on the repository's default branch for the manual **Run workflow** button to appear. Ensure the release tag also contains the workflow. Before tagging a version, update `version` in `Cargo.toml` and refresh `Cargo.lock` as appropriate.
- Release uploads use the built-in `GITHUB_TOKEN` with `contents: write` only in the publishing job; no personal access token is required.

Linux release binaries are built on Ubuntu 22.04 and require glibc 2.35 or newer, plus the graphical runtime dependencies described above. Native graphical and router tests remain necessary. The separate **Rust checks** workflow runs formatting, Clippy, and tests on pushes and pull requests.

## Local Linux build with Docker

On an x86-64 Docker installation using Linux containers, run from the project directory:

```text
docker build --target export --output type=local,dest=dist/linux .
```

This compiles and tests the application in a Debian Bookworm Rust build container, then exports the Linux executable and README to `dist/linux/`. It does not launch a graphical application or access a router. On Docker Desktop, select the Linux engine; if an environment variable overrides the engine, use `docker --context desktop-linux build --target export --output type=local,dest=dist/linux .`.

The local Docker binary requires glibc 2.36 or newer because its build environment is Debian Bookworm. The GitHub Linux package uses the older Ubuntu baseline described above. Docker builds download their base image, Debian build packages, and Rust dependencies as needed.

## Project structure

```text
src/main.rs                    Entry point and privilege check
src/app.rs                     User interface and input handling
src/backend.rs                 CLI checks, background process, and output buffer
src/adapters.rs                Adapter discovery from CLI help
src/validation.rs              MAC address and file validation
src/platform/mod.rs            Platform implementation selection
src/platform/platform-win.rs   Windows privileges and process launch/stop
src/platform/platform-linux.rs Linux privileges and process launch/stop
```

The GUI, CLI, and driver are separate components. When distributing them together, check the license and redistribution terms of ap51-flash and Npcap in particular.
