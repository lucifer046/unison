# Changelog

Everything that has changed in Unison Audio (called Unison before 0.5.0), newest first.

- Download: [latest release](https://github.com/lucifer046/unison-audio/releases/latest)
- Website: [lucifer046.github.io/unison-audio](https://lucifer046.github.io/unison-audio/)

## Unison Audio 0.5.0: 24 December 2026

**New**
- **Linux support,** with the same window and features as on Windows. Works with PipeWire and
  PulseAudio on Debian, Ubuntu, Arch and their relatives.
- Linux downloads: a `.deb` that updates with your system, an AppImage and a `.tar.gz` that update
  themselves (`--auto-update off` stops that), and a `PKGBUILD` for Arch.
- `--version`, and a count of gaps in the sound in `--diag`.

**Changed**
- **New name: Unison Audio.** The program is now `unison-audio` (`unison-audio.exe` on Windows).
  Your settings are carried over. The website moved to
  [lucifer046.github.io/unison-audio](https://lucifer046.github.io/unison-audio/).
- If no sound settings app can be opened, the window now says so.

## Unison 0.4.1: 22 December 2026

**Fixed**
- Pressing Pause or closing the window could freeze the app for up to 1.5 seconds while it was
  retrying a sound device that wouldn't open.
- A crash while saving could lose your settings. The old settings now stay safe until the new
  ones are fully written.

## Website and project: 22 December 2026

### Website

- **Redesigned the For developers section:** it now shows how sound travels through the app, drawn
  to scale, with the build commands and project links in the same panel.
- **Sample devices** in the app screenshots now have made-up names.
- **Launched the website** on GitHub Pages, from the `docs/` folder. It is plain HTML, CSS and
  JavaScript with no build step, in dark and light themes, for phones up to desktops.
- **Live demo at the top:** switch devices on and off and watch their sound waves fall into step.
- **Sync demo:** play a beat, hear the Bluetooth echo, and move the delay until both beats land
  together.
- **Direct download** button for the latest `unison.exe`, with a note about the Windows warning.
- **For developers** section with the source code, releases, issues and build commands.
- **Link preview image** (1280x640, 36 KB) for when the website is shared.
- **Design polish:** framed demos, illustrated feature panels, reworked platform and link lists,
  consistent columns and spacing, and sharper app screenshots.

### Project

- Added this changelog, and an [engineering log](ENGINEERING_LOG.md) of bugs, causes and decisions.
- Added `AGENTS.md`, and a rule that commits and pull requests carry no AI attribution.
- Rewrote the commit history to remove co-author lines. The files and dates did not change, but
  commit IDs did, so **a copy cloned before this needs to be cloned again**.
- README: added the download link and what to do about the Windows warning.
- The screenshot tool gained `--healthy`, which shows every sample device as available.

## Unison 0.4.0: 22 December 2026

The first public release, and a full rewrite in Rust. The app was called Multi Audio before this.
[Release page](https://github.com/lucifer046/unison-audio/releases/tag/v0.4.0)

### Added

- One `unison.exe` of about 12 MB, using about 40 MB of memory. There is nothing to install.
- Devices stay locked together: small clock differences between them are corrected all the time,
  so they don't drift apart during a long film.
- **−** and **+** buttons that move a device's delay by 10 ms.
- A new name, logo and app icon.
- `unison --diag`, a live health check for every output.
- The MIT license.

### Changed

- The window is now one compact list in graphite and amber, and the title bar matches it.
- There is no Start button. Switching a device on starts it, and **Pause** stops all of them.
- Capture and playback now wait for the sound card's own signal instead of checking on a timer.

### Known limits

- Windows only. Linux is next, then macOS.
- The exe isn't code-signed, so Windows may show "Windows protected your PC".
- Only the extra devices can be delayed. For the best sync, make the Bluetooth device the
  system default and delay the wired ones.

## Multi Audio 0.2.0: 21 December 2026

A rebuild in Python with a new Qt window. Not published as a release.

### Added

- Plays on any number of devices, not just two.
- A volume, a delay and an on/off switch for each device. Volume is the system's own.
- Dark and light themes, live level meters, and a device list that updates by itself.
- Remembers your devices and settings.
- Tests that run on the real sound card, and a diagnostics tool.

### Fixed

- Harsh buzzing on the extra devices. They were receiving only about 25,000 of the 48,000 audio
  frames they needed each second.

## DualAudio Share: 21 December 2026

The original app, in Python. Not published as a release.

- Played the computer's sound on two devices: Bluetooth earbuds and wired earphones.
- A Bluetooth delay slider, a separate volume for the second listener, a level meter and a test
  chime.
- A window and a command-line mode.
