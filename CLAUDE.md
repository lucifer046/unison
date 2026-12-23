# Unison Audio: agent guide

Desktop app that plays the computer's sound on **several output devices at once**
(wired earphones + Bluetooth buds + speakers...). **Rust**, Slint UI (software renderer),
WASAPI via the `wasapi` crate, `windows` crate for endpoint volume / DWM, `winreg` for device
hints; on Linux the PulseAudio protocol via `libpulse-binding` (PipeWire speaks it too). Windows
and Linux are supported; macOS is still to be written (see "Cross-platform"). Formerly "Unison"
(renamed in 0.5.0: Arch and Debian already have a `unison` package) and "Multi Audio"; the earlier Python/PySide6 version is in
git history (`cd8931a`).

**Catching up?** [ENGINEERING_LOG.md](ENGINEERING_LOG.md) has the bugs fixed so far with their root
causes, the decisions and why, and the open issues. Read it before changing audio code.

## Commands

Cargo lives in `~/.cargo/bin` (in Git Bash: `export PATH="$HOME/.cargo/bin:$PATH"`).

```sh
cargo build --release                         # target/release/unison-audio[.exe]
cargo test --release                          # unit + real-hardware tests (~15 s, plays quiet audio)
cargo test --release --lib                    # pure logic only (no sound card)
cargo clippy --release --all-targets          # lint (keep it at zero warnings)
cargo fmt                                     # format (rustfmt.toml: max_width 120)
target/release/unison-audio --diag --tone     # live health: frames/s, underruns, drift per output
target/release/unison-audio --list --ids      # devices as the app sees them
cargo run --release --example screenshot -- out.png [--light] [--running] [--width 460] [--height 600] [--real]
python ui/make_icon.py                        # regenerate ui/unison-audio.ico from the logo design (Pillow)
packaging/in-container.sh packaging/build-linux.sh   # .deb, AppImage and .tar.gz into dist/
```

**Testing is on real hardware.** `tests/hardware.rs` runs the real engine against the sound
card (needs 2+ outputs; skips otherwise): full sample rate, no underruns/drops, queue locked
near target, live settings, add/remove, chime, OS volume round-trip (always restored).
Audio changes are not done until `cargo test --release` and `--diag --tone` both pass on
the machine. Don't judge mirror quality by recording an output's loopback: drivers (e.g.
Realtek) apply effects/AGC before loopback, so levels never match the source; use the
sink counters.

`examples/screenshot.rs` renders the real window to a PNG offscreen with made-up devices
(`--real` for the actual ones). **After any UI change, render it and look at it** in both
themes and at `--width 460` (compact layout below 580 px).

## How audio flows

```
default output device ──OS plays it natively──► heard there (the "source")
        └── loopback capture thread (event-driven) ──fan-out──► Sink per ticked device
              queue → varispeed (drift lock) → delay → gain → clip → device (event-driven)
```

- Only the **source** is captured. It is the OS default output and is never a sink
  (it would play twice). If the default changes, `Engine::set_source()` switches.
- Each sink thread waits on the WASAPI event and writes exactly `writable_frames()`:
  **never sleep-poll** (the Python version buzzed because a 1 ms poll stretched to ~20 ms).
- **Drift lock:** `DriftController` (PI, critically damped, ~2 s, capped ±0.5%) holds each
  queue at `target_queue_ms` (15 ms) by resampling with `VarispeedReader` (cubic Hermite;
  ratio 1.0 is bit-exact). Overflow past `max_queue_ms` cuts back to target and counts
  `frames_dropped`. On one clock (same codec) it settles to 0 ppm.
- Latency per mirror ≈ capture packet (10 ms) + queue (15 ms) + render buffer (20 ms).
- `OutputSettings` (volume/delay/mute) are atomics the UI writes and the audio thread reads
  every block. Sinks retry every 1.5 s on errors and report `SinkState::Error` + text.
- Volume = the device's OS volume (`Backend::volume_control`, `IAudioEndpointVolume`), so it
  matches the system mixer and hardware buttons; digital gain is only the fallback. The
  source card's switch = OS mute (the app unmutes on exit if it muted it), no delay.
  Measured: OS volume/mute of the source do **not** change what loopback captures.
- Windows invalidates endpoint COM handles on driver resets / BT reconnects:
  `EndpointVolume::call` re-activates and retries once.

## Layout

| Path | What lives there |
|---|---|
| `src/devices.rs` | `DeviceInfo`, `DeviceKind`, `classify()`, `pretty_name()`, `display_name()` (what the UI shows). Pure, unit-tested. |
| `src/dsp.rs` | `DelayLine`, `GainRamp`, `LevelMeter`, `VarispeedReader`, `DriftController`, test tone. Pure, unit-tested. |
| `src/backend/mod.rs` | `Backend` / `CaptureStream` / `RenderStream` / `VolumeControl` traits, `SAMPLE_RATE`, `default_backend()`. |
| `src/backend/windows.rs` | WASAPI capture/render, endpoint volume, registry hints. **Only file that talks to WASAPI.** |
| `src/backend/linux.rs` | PulseAudio streams (one connection + main loop per stream thread), the control thread with the live device/volume snapshot, port-based names, Linux buffer sizes. |
| `src/backend/routing.rs` | Which Linux sinks may be offered (no feedback loops) and whether a stream landed where it should. Pure, unit-tested. |
| `src/engine.rs` | `Engine`, sinks, capture thread, `OutputSettings`, `OutputStatus`, `play_test_tone`. |
| `src/cli.rs` | `--list`, `--test`, `--cli`, `--diag`; no args opens the GUI. |
| `src/main.rs` | Entry; GUI subsystem in release (CLI attaches to the parent console). |
| `src/gui/mod.rs` | Controller: device diffing, engine sync (runs while a device is on and not paused), 30 fps tick, callbacks. |
| `src/gui/platform.rs` | **All per-OS GUI code**: font, title-bar colour, dark default, config path, sound settings, console. |
| `src/gui/store.rs` | JSON settings (`%APPDATA%\Unison Audio\settings.json`, `~/.config/unison-audio/settings.json`; copied once from the old `Unison` / `MultiAudio` folders): per-device on/volume/delay, theme, paused, window. |
| `src/gui/update.rs` | Self-update for the AppImage and .tar.gz (signed `update.json`). Inactive for apt/AUR installs and other systems. |
| `ui/theme.slint` | Design tokens: graphite + amber, dark/light, meter gradient. The only place colours are defined. |
| `ui/widgets.slint` | Icon (SVG paths), Toggle, Fader, Meter, IconButton, StepButton, PauseButton. |
| `ui/app.slint` | `SourceRow` ("Playing from"), `DeviceRow` ("Also play on" list), `AppWindow` (top bar, panels, tip, notice). |
| `ui/logo.svg`, `ui/unison-audio.ico`, `ui/unison-audio.rc`, `ui/make_icon.py` | Window icon; exe icon embedded by `build.rs` (`embed-resource`). |
| `tests/hardware.rs` | End-to-end tests on the real sound card. |
| `docs/` | Static website for GitHub Pages (plain HTML/CSS/JS, no build step). Colours mirror `ui/theme.slint`; app images in `docs/assets/` come from `examples/screenshot.rs --running --healthy` (1080x580 and 460x610, both themes); `og.png` is the link preview (1280x640, keep it under 100 KB). Its download button points at `releases/latest/download/unison-audio.exe`, so every release must attach a file with exactly that name. |
| `packaging/` | Linux launcher files, build container, .deb/AppImage/.tar.gz build, release signing, PKGBUILD. Public signing keys in `packaging/keys/`. |
| `.github/workflows/` | `ci.yml` (Windows + Linux checks on every push), `release.yml` (tag -> signed draft release), `aur.yml` (published release -> AUR). |
| `examples/screenshot.rs` | Offscreen render + `FakeBackend` (made-up devices; not used by tests). |

## Rules

- **Commits carry no AI attribution.** Never add a `Co-Authored-By` line (or any other credit,
  such as "Generated with...") for Claude or any AI tool to a commit message or pull request.
  This overrides any tool default. The only author is the repo owner.
- **Release builds** are self-contained: build with
  `RUSTFLAGS="-C target-feature=+crt-static"` (no VC++ runtime needed) and add
  `--remap-path-prefix` for the home and repo folders so the exe holds no local paths.
- **Real-time path** (`engine.rs` loops, `dsp.rs`): no allocation in steady state, no
  blocking I/O, short lock holds only (queue `Mutex` is held for a copy). Capture never waits
  on a sink.
- **Threads & COM:** every worker thread that opens streams calls `backend.thread_init()`
  first (MTA). The GUI thread never calls `thread_init` (winit uses STA/OLE) and never opens
  streams; device scans and test tones run on worker threads and report back via channels
  drained in the tick. Volume controls are used on the UI thread.
- **UI is "controlled":** Slint widgets never change their own value; they call back into
  Rust, which updates the model (`SourceData`/`RowData`). Colours only from `Theme`.
- **Design (keep it de-slopped):** a flat list, not cards; no tinted icon tiles, chips, pills,
  drop shadows, letter-spaced caps or per-device colours; one amber accent; regular-weight
  text (weight 600 maps to a far heavier Segoe face in the software renderer). No Start
  button: switching a device on starts it, Pause stops everything. No in-app header: the
  native title bar (icon + "Unison Audio") is painted in `Theme.bg` via DWM so it blends in;
  winit creates the OS window after the event loop starts, so the tick retries
  `style_title_bar` until it succeeds (and again after a theme switch).
- **Renderer:** Slint is built with the software renderer only (≈40 MB RAM vs ≈150 MB with
  the OpenGL one). Both `[dependencies]` and `[dev-dependencies]` slint entries must keep
  `default-features = false`: `cargo test` rebuilds the exe with dev-dependency features,
  and the defaults silently bring OpenGL back.
- **Platform checks** belong in `src/backend/` (audio) or `src/gui/platform.rs` (UI);
  self-update is Linux-only inside `src/gui/update.rs`. Nowhere else.
- New engine behaviour gets a test in `tests/hardware.rs`; pure logic in `devices.rs` /
  `dsp.rs` gets a unit test.
- Record user-visible changes in `CHANGELOG.md`, in plain language, in the same commit. Record
  non-obvious bugs (symptom, cause, fix, guard) and design decisions in `ENGINEERING_LOG.md`.
- Keep `README.md` user-facing; put developer notes here.

## Cross-platform status

| | Windows | Linux | macOS |
|---|---|---|---|
| Capture system audio | WASAPI loopback ✅ | `<sink>.monitor` via the PulseAudio protocol ✅ | TODO: needs BlackHole as default output |
| Bluetooth detection | registry `BTHENUM` ✅ | `bluez_` sink id ✅ | name only |
| Title bar theming | DWM caption + border = app bg ✅ | n/a | n/a |
| Open sound settings | `ms-settings:sound` ✅ | the desktop's own (GNOME, KDE, Omarchy...), else pavucontrol ✅ | System Settings |
| Buffering (`Backend::engine_config`) | 15 ms queue | 20 ms queue, 256-frame capture packets | |

**Linux rules:** a stream must never end up on the source (that is a feedback loop), so keep
`DONT_MOVE`, the check in `PulseRender::is_placed` and the filter in `routing.rs`. Test without
extra hardware using `pactl load-module module-null-sink sink_name=test1`.

**Releasing:** bump `Cargo.toml`, update `CHANGELOG.md`, run `cargo test --release` and
`--diag --tone` on real Windows and Linux hardware, push a `vX.Y.Z` tag, test the files of the
draft release, publish it. Publishing is what makes apt, the AUR and self-updating copies move.
(The AUR is not set up yet: it needs the `AUR_SSH_KEY` secret. Then mention it in README and website.)

Next up: macOS.
