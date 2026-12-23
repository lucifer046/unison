# Engineering log

What was built, what broke, why, and how it was fixed. Written so an AI agent (or a new
developer) can catch up without redoing the investigation.

**Where to look**

| You want | Read |
|---|---|
| Commands, architecture, file map, rules | [CLAUDE.md](CLAUDE.md) (read it first) |
| Bugs, root causes, decisions, open issues | this file |
| User-facing changes per version | [CHANGELOG.md](CHANGELOG.md) |
| How to use the app | [README.md](README.md) |

**Keeping it useful:** after fixing a non-obvious bug or making a design decision, add an entry
in the same commit: symptom, cause, fix, where, and how it is guarded. If an entry stops being
true, correct it. The code wins over this file.

## Current state (24 December 2026)

- **App:** 0.5.0 (released 24 December 2026), Rust + Slint, on Windows and Linux. macOS has no audio backend yet:
  `default_backend()` returns an error there.
- **Name:** Unison Audio since 0.5.0 (repository, program, package). Releases up to 0.4.1 contain
  `unison.exe`; from 0.5.0 on it is `unison-audio.exe`.
- **Website:** `docs/`, served by GitHub Pages from `main`. A push to `main` publishes it.
- **Next:** macOS. See "Starting points" at the end.

## Timeline

| Stage | Commit | What it was |
|---|---|---|
| DualAudio Share | `9d47fd6` | Python. One source, one mirrored device. |
| Multi Audio 0.2.0 | `cd8931a` | Python + PySide6 rebuild. Any number of outputs. |
| Unison 0.4.0 | `d72f662` | Rust + Slint rewrite, renamed. Tag `v0.4.0` is `5969203`. |
| Website, release, docs | `9a427fd` onwards | `docs/`, changelog, agent files. |
| Unison 0.4.1 | tag `v0.4.1` | Fixes U7 and U8. |
| Unison Audio 0.5.0 | tag `v0.5.0` | Linux, packages and updates, new name. |

Old code is readable with `git show <commit>:<path>`, for example
`git show cd8931a:multiaudio/engine.py`.

## Bugs fixed: audio

### A1. Mirrored outputs buzzed harshly
- **Symptom:** a harsh buzz on every mirrored device. Health counters showed about 25,000 of
  48,000 frames per second reaching the device.
- **Cause:** the Python `soundcard` library's `play()` waits for buffer space with
  `time.sleep(0.001)`. With other audio threads running, that sleep stretched to about 20 ms, so
  the device buffer kept running dry.
- **Fix in 0.2.0:** write only `min(writable_frames, pending)`, so `play()` never waits.
- **Fix in 0.4.0:** removed the whole class of bug. Each sink waits on the WASAPI event and
  writes exactly what fits (`play_loop` in `src/engine.rs`, `WasapiRender` in
  `src/backend/windows.rs`).
- **Guard:** `every_output_plays_full_rate_without_glitches` in `tests/hardware.rs`.
- **Lesson:** never sleep-poll on the audio path. Check the Linux backend for the same mistake.

### A2. Devices slowly drifted apart, or audio jumped
- **Cause:** two devices never run at exactly the same clock speed, so a queue between them
  slowly fills or empties. Python 0.2.0 only capped the queue and dropped the excess, which
  limits latency but makes audible jumps.
- **Fix:** `DriftController` (a PI controller) holds each queue at 15 ms by playing up to 0.5%
  faster or slower through `VarispeedReader` (cubic Hermite). At ratio 1.0 it is bit-exact.
- **Details that matter:** critically damped at 0.5 rad/s, input smoothed over 0.15 s,
  anti-windup when saturated. The reader's own buffered frames count as queue level. It resets
  after a long silence or an overflow cut, so old history can't cause a wrong correction.
- **Guard:** `queue_stays_locked_near_target`, plus unit tests in `src/dsp.rs`.

### A3. Latency could build up
- **Cause:** the original app queued up to 100 blocks of 1024 frames, about 2 seconds of sound.
- **Fix:** 0.2.0 used a small drop-oldest queue. 0.4.0 holds 15 ms and, past 150 ms, cuts back to
  the target and counts `frames_dropped`. A sink also clears its queue when it (re)opens, so no
  stale audio plays.

### A4. Changing the delay restarted from silence
- **Cause:** the original rebuilt its delay buffer at every change, and looped over samples in
  Python.
- **Fix:** `DelayLine` keeps the stream going. A longer delay inserts silence, a shorter one
  skips audio.
- **Guard:** `delay_line_delays_and_changes_without_reset`.

### A5. Zipper noise when moving the volume
- **Fix:** `GainRamp` glides to the new gain across one block. It only applies to the digital
  fallback and mute; normal volume is the device's own OS volume.

### A6. Volume control stopped working after a reconnect
- **Cause:** Windows invalidates endpoint COM interfaces when a driver resets or a Bluetooth
  device reconnects.
- **Fix:** `EndpointVolume::call` re-activates the interface and retries once.

### A7. The test chime was cut off
- **Cause:** the write returns once data is queued, and closing the stream discards the rest.
- **Fix:** the chime ends with 200 ms of silence and the thread waits 80 ms before closing.

### A8. Loopback goes quiet when nothing plays
- **Behaviour, not a bug:** WASAPI loopback sends no packets during silence, so a capture
  timeout is normal and must not be treated as an error. Sinks play silence and meters fall
  by themselves.

### A9. Linux: gaps and a slow start with a Bluetooth source
- **Symptom:** 1 to 4 short gaps per second in the mirrored sound while every counter looked fine,
  and about 85 ms of extra delay that took 15 s to go away after starting.
- **Cause:** 10 ms capture packets (480 frames) don't fit PipeWire's cycles of 256 or 512 frames, so
  they arrived in bursts (measured: 16 ms of jitter on wired, 22 ms on Bluetooth). The 15 ms queue
  ran empty. A Bluetooth device that wakes up also delivers a backlog.
- **Fix:** 256-frame packets (7 and 17 ms), a 20 ms queue and a 60 ms cap, for Linux only
  (`PulseBackend::engine_config`).
- **Guard:** the new `gaps` counter in `--diag` and in `every_output_plays_full_rate_without_glitches`.

### A10. Linux: ways to create a feedback loop
- **Cause:** effects show up as outputs but play into another output, possibly the source. And when
  a device disappears, the sound server can move its stream to the default output: the source.
- **Fix:** `routing.rs` follows the connections and leaves such outputs out of the list. Streams are
  opened with `DONT_MOVE`, and `PulseRender` checks where each one landed, allowing only a
  WirePlumber "smart filter" that plays into the wanted device.
- **Guard:** unit tests in `routing.rs`.

### A11. Linux: a mute could flip back for a moment
- **Cause:** a device report requested just before a volume change could arrive after the change was
  confirmed, and overwrote it with the old value.
- **Fix:** `ControlState::changes`: a report requested before the latest change doesn't touch volume.
- **Guard:** `os_volume_round_trips_and_does_not_change_capture` (failed every time in CI before).

## Bugs fixed: app window and build

### U1. The title bar was not coloured at startup
- **Cause:** winit creates the OS window after the event loop starts, so there is no handle yet.
- **Fix:** `style_title_bar` returns false until the window exists and the 30 fps tick retries.
  A theme switch clears the flag so the colours are applied again.

### U2. COM conflicts between the window and audio
- **Cause:** winit needs an STA thread; the audio threads use MTA.
- **Fix:** only worker threads call `thread_init()`. The GUI thread never does, and never opens
  streams. In `main.rs` the GUI starts before `thread_init()` is called.

### U3. Memory jumped from about 40 MB to about 150 MB
- **Cause:** `cargo test` rebuilds the exe with dev-dependency features, and Slint's default
  features bring back the OpenGL renderer.
- **Fix:** both Slint entries in `Cargo.toml` set `default-features = false`. Keep it that way.

### U4. Text looked far too heavy
- **Cause:** in the software renderer, weight 600 picks a much heavier Segoe face.
- **Fix:** regular-weight text throughout the app.

### U5. The source could stay muted after closing
- **Fix:** the app tracks `muted_by_app` and unmutes on exit, when the device disappears, or when
  it stops being the source. A mute changed outside the app is left alone.

### U6. Device names meant nothing to people
- **Cause:** Windows reports names such as `Speakers (Realtek(R) Audio)`.
- **Fix:** `display_name()` shows the product, except for chip names, where it shows the endpoint
  type. `classify()` trusts registry facts first, then the device id, then the name.
- **Guard:** table-driven unit tests in `src/devices.rs`.

### U7. Pause or closing could freeze the window for up to 1.5 s
- **Cause:** `Engine::stop()` waits for the capture thread on the UI thread, and that thread slept
  through its whole 1.5 s retry delay when the source could not be opened (measured: 1.495 s).
- **Fix:** both capture delays and the sink retry use `pause_unless_stopped`, which checks the
  stop flag every 50 ms. Never use a plain long `sleep` in a thread the UI waits for.
- **Guard:** `stop_is_quick_while_capture_is_retrying` in `src/engine.rs`.

### U8. A crash while saving could lose all settings
- **Cause:** the settings file was overwritten in place, and an unreadable file falls back to
  defaults. A reader running alongside the saves caught incomplete files.
- **Fix:** `write_atomic` in `src/gui/store.rs` writes `settings.json.tmp`, flushes it to disk,
  then renames it over the old file.
- **Guard:** `settings_file_is_never_half_written` and
  `settings_round_trip_and_leave_no_temporary_file`.

## Bugs fixed: release and website

| # | Problem | Cause | Fix |
|---|---|---|---|
| R1 | The exe contained the builder's home folder path | Rust embeds source and build paths | `--remap-path-prefix` for the home, repo and target folders. Search the exe for your username before publishing. |
| R2 | The exe could need the Visual C++ runtime | Default dynamic C runtime | `-C target-feature=+crt-static` |
| R3 | The Arch package failed to link (undefined `aws_lc` symbols) | `makepkg` adds LTO flags to C code, which Rust's linker step can't use | `options=('!lto')` in the PKGBUILD. Build it in a clean `archlinux:base-devel` container before publishing. |
| W1 | The last beat in the sync demo was cut off | The time span didn't fit whole beats | The span is exactly two beats |
| W2 | Beats changed shape as the slider moved | Bars sat on a fixed grid, not on the beat | Bars are counted from each beat's start |
| W3 | The two feature panels' divider lines didn't line up | Each panel sized its own rows | CSS `subgrid` |
| W4 | App screenshot looked stretched | An 860 px window shown at about 1200 px | Rendered at 1080 px |

## Decisions, and why

- **Only the default output is captured, and it is never mirrored to itself.** It would play
  twice. The engine drops it from the sinks if it becomes the source.
- **Only mirrored devices can be delayed.** The operating system plays the source directly. So
  the best sync is to make the slowest device (Bluetooth) the default and delay the others.
- **Volume is the OS volume.** It matches the system mixer and hardware buttons. Measured on real
  hardware: changing or muting the source does not change what loopback captures.
- **Rust instead of Python:** less disk and memory, one file, and event-driven audio.
- **Software renderer instead of OpenGL:** about 40 MB of memory instead of about 150 MB.
- **No Start button.** Switching a device on is the start. Switching one on also lifts a pause.
- **Failures don't stop the rest.** Each sink has its own thread, retries every 1.5 s, and shows
  its error in the list.
- **Linux uses the PulseAudio protocol, not PipeWire's own.** It works with both sound servers,
  and with a stable C library that every desktop already has.
- **The Linux package is called `unison-audio`,** because `unison` is a file synchroniser in Arch
  and Debian. The whole project took that name in 0.5.0.
- **Updates:** apt reads the release page itself as a repository (index files are release
  assets), the AUR package is pushed when a release is published (once the `AUR_SSH_KEY` secret exists), and only the AppImage and .tar.gz
  update themselves. Their manifest is signed, because a hash from the same server proves nothing.
- **Settings are atomics.** The UI writes and the audio thread reads each block, with no locks.
- **Tests use the real sound card.** Don't judge quality by recording an output's loopback:
  drivers add effects before it. Use the sink counters.
- **The website has no build step or dependencies,** and reuses the colours from `ui/theme.slint`.
- **The website's light accent is darker than the app's** (`#a26310`, not `#B36F14`) so white
  button text stays readable.

## Open issues

Confirmed:

- No macOS audio backend.
- On classic PulseAudio (not PipeWire), a volume or mute done in software also changes what can be
  captured, so the mirrors follow the source (`Backend::capture_ignores_volume`). Undoing it with
  gain would bring up noise, and can't undo a mute.
- Not on the AUR yet: that needs the owner's AUR account. Until then the release carries a PKGBUILD.
- The exe is unsigned, so SmartScreen warns people.
- The exe has no version information in its file properties.

## Working on this repo: traps

- **The commit history was rewritten on 22 December 2026** to remove co-author lines. Commit IDs
  from before then no longer match. Never add AI attribution to commits or pull requests.
- **A release must attach a file named exactly `unison-audio.exe`.** The website and README link to
  `releases/latest/download/unison-audio.exe`.
- **Virtual PulseAudio outputs (`module-null-sink`) play about 2 s late at first** and look too slow
  in `--diag` until then. Keep a low-latency `parec` running on them when measuring.
- **`examples/screenshot.rs` shows one device as unplugged** on purpose. Use `--healthy` for
  marketing images.
- **The website's lane demo and app screenshots use made-up devices.**
- **Check the website at 375, 800, 1100 and 1440 px, in both themes,** after any change.

## Starting points

**macOS backend.** There is no built-in loopback, so the user needs a virtual device such as
BlackHole as the default output.
