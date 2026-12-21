# Multi Audio: agent guide

Desktop app that plays the computer's sound on **several output devices at once**
(wired earphones + Bluetooth buds + speakers...). Python 3.10+, PySide6 (Qt) GUI,
`soundcard` for audio, numpy for DSP, pycaw for OS volume on Windows. Windows is the primary target; Linux and
macOS must keep working (see "Cross-platform" below).

## Commands

```sh
python -m venv .venv && .venv/Scripts/python -m pip install -e .[dev]   # Linux/mac: .venv/bin/python
.venv/Scripts/python -m pytest              # all tests; hardware tests play quiet audio (~15 s)
.venv/Scripts/python -m pytest -m "not hardware"   # pure logic only (no sound card)
.venv/Scripts/python -m multiaudio.diagnostics     # live health: frames/s, drops, underruns per output
.venv/Scripts/python -m ruff check .        # lint
.venv/Scripts/python -m ruff format .       # format
.venv/Scripts/python -m multiaudio          # GUI
.venv/Scripts/python -m multiaudio --list   # devices as the app sees them
.venv/Scripts/python tools/screenshot.py out.png --fake [--light] [--running] [--width 700]
```

**Testing is on real hardware.** `tests/test_hardware.py` runs the real engine against
the sound card (needs 2+ outputs; skips otherwise) and checks each output plays at the
full sample rate with no drops/underruns. Audio changes are not done until
`pytest` and `python -m multiaudio.diagnostics` both pass on the machine. Don't judge
mirror quality by recording an output's loopback: drivers (e.g. Realtek) apply speaker
effects before loopback, so it never matches the source; use the sink counters.

`tools/screenshot.py` renders the real window to a PNG. `--fake` uses
`tools/demo_backend.py` (made-up devices, only for showing UI states). **After any GUI change, take a screenshot and look at it** in both themes
and at a narrow width (`--width 700`).

## How audio flows

```
default output device ──OS plays it natively──► heard there (the "source")
        └── loopback capture (1 thread) ──fan-out──► OutputSink per ticked device
                                                     (queue → delay → gain → clip → play)
```

- Only the **source** is captured. It is the OS default output and is never a sink
  (that would play it twice). If the default changes, `engine.set_source()` switches.
- Each sink has its own thread, a **small** queue (`max_latency_ms`, drop-oldest) so
  latency can't creep up, and its own `OutputSettings` (volume/delay/mute) that the UI
  mutates in place and the audio thread reads every block.
- Sinks retry every 1.5 s on errors (unplugged, format refused) and report
  `SinkState.ERROR` + `error` text for the UI.
- Mirrored devices are always a little behind the source; only they can be delayed.
  Best sync = make the slowest device (Bluetooth) the OS default.
- **Every device gets the same `DeviceCard`** (one "Devices" grid, default first).
  Volume = the device's OS volume via `backend.volume_control()` (pycaw on Windows), so it
  matches the system mixer and hardware buttons; digital gain is only the fallback where
  the OS has no volume API. The source card's switch = OS mute (the app unmutes on exit
  if it muted it) and it has no delay. Measured: OS volume/mute of the source do **not**
  change what loopback captures, so they never affect the mirrors.
- Windows invalidates endpoint COM handles on driver resets / BT reconnects:
  `_WindowsVolume._call` re-activates and retries. Hardware tests that change volume must
  restore it in a `finally` (see the `source_volume` fixture).

## Layout

| Path | What lives there |
|---|---|
| `multiaudio/devices.py` | `DeviceInfo`, `DeviceKind`, `classify()`, `pretty_name()`, Windows registry hints. Pure, tested. |
| `multiaudio/dsp.py` | `DelayLine`, `GainRamp`, `LevelMeter`, `ensure_channels`, test tone. Pure numpy, tested. |
| `multiaudio/backend.py` | `AudioBackend` protocol + `SoundcardBackend`. **Only file that imports `soundcard`.** |
| `multiaudio/engine.py` | `MultiOutputEngine`, `OutputSink`, `OutputSettings`, `play_test_tone`. |
| `multiaudio/cli.py` | argparse entry (`--list`, `--test`, `--cli`); default opens the GUI. |
| `multiaudio/gui/app.py` | QApplication setup, fonts, theme bootstrap, `run_gui()`. |
| `multiaudio/gui/main_window.py` | Controller: device diffing, engine sync, 30 fps status tick, banner. |
| `multiaudio/gui/cards.py` | `DeviceCard` (every device, incl. the source) and `EmptyCard`. |
| `multiaudio/gui/widgets.py` | Custom-painted widgets: `ToggleSwitch`, `LevelBar`, `KindTile`, `StatusLabel`, `ValueSlider`, `ElidedLabel`. |
| `multiaudio/gui/theme.py` | Design tokens (`DARK`, `LIGHT` palettes) + the whole Qt stylesheet. |
| `multiaudio/gui/icons.py` | Vector icons drawn with QPainter (no emoji / icon fonts). |
| `multiaudio/gui/platform.py` | **All per-OS GUI code**: title-bar colour, app id, "open sound settings". |
| `multiaudio/gui/watcher.py` | Background device polling (2 s) → `devicesChanged` signal. |
| `multiaudio/gui/store.py` | QSettings persistence: per-device on/volume/delay, theme, geometry. |
| `multiaudio/diagnostics.py` | Real-hardware health check (per-output frames/s, drops, underruns). |
| `tests/test_hardware.py` | End-to-end tests on the real sound card. |
| `tools/demo_backend.py` | Made-up devices for `screenshot.py --fake` only (not used by tests). |

## Rules

- **Real-time path** (`engine.py` sink/capture loops, `dsp.py`): numpy only, no per-sample
  Python loops, no allocation-heavy work, never block the capture thread (`push` is non-blocking).
- **Never let `soundcard`'s `play()` wait for buffer space.** It polls with `time.sleep(0.001)`,
  which stretches to ~20 ms when other audio threads run: 512-frame writes then reach only
  ~25k of 48k frames/s and the mirror buzzes. Sinks write `min(player.writable_frames(),
  pending)`. Backends that can't report free space return `None` (blocking fallback;
  Linux/PulseAudio still needs checking for the same problem).
- **Threads & COM**: every worker thread that touches audio calls `backend.thread_init()` first
  (joins the COM MTA on Windows). The GUI thread never calls the backend directly; device scans
  run in `DeviceWatcher`, test tones in a thread. Create the backend *after* `QApplication`.
- **Styling**: colours only from `theme.current()` / the stylesheet, never hard-coded in widgets.
  Stylesheet hooks are dynamic properties (`role`, `variant`, `active`, `error`, `tone`); change
  them with `widgets.set_prop()` so Qt re-polishes. Qt stylesheets ignore `letter-spacing`
  and only accept `font-weight` in hundreds.
- **Platform checks** belong in `backend.py` (audio) or `gui/platform.py` (UI). Nowhere else.
- New engine behaviour gets a test in `tests/test_hardware.py`; pure logic in `devices.py` /
  `dsp.py` gets a plain unit test.
- Keep `README.md` user-facing; put developer notes here.

## Cross-platform status

| | Windows | Linux | macOS |
|---|---|---|---|
| Capture system audio | WASAPI loopback ✅ | PulseAudio/PipeWire `<sink>.monitor` (untested) | ❌ needs BlackHole as default output |
| Bluetooth detection | registry `BTHENUM` ✅ | `bluez_` sink id | name only |
| Title bar theming | DWM ✅ | n/a | n/a |
| Open sound settings | `ms-settings:sound` ✅ | pavucontrol / GNOME / KDE | System Settings |

Next up: verify and tune on Linux (fonts, device ids, monitor capture), then macOS.
