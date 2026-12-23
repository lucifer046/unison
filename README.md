# Unison Audio

Play your computer's sound on **several outputs at the same time**: wired earphones,
Bluetooth earbuds, speakers, a TV over HDMI. Watch a movie with friends, each on their
own earphones.

A single small program for Windows and Linux (an 8 to 12 MB download, about 45 MB of RAM).

## What it does

- Lists **every output device** on your computer and keeps the list up to date as you
  plug in or pair devices.
- Switch on any number of them and they play together right away. **Pause** stops all of them.
- **Per-device volume** (the same as the system volume mixer) and **per-device delay**, so
  Bluetooth and wired line up.
- Devices stay **locked together**: tiny clock differences between devices are corrected
  continuously, so they don't drift apart during a long movie.
- A live level meter on each device, and a clear message when one is unavailable.
- Works with any app (browser, VLC, Netflix, games). No drivers or virtual cables.
- Remembers your choices: devices you left on play again next time.
- Dark and light themes.

## Run

**Windows:** [download `unison-audio.exe`](https://github.com/lucifer046/unison-audio/releases/latest/download/unison-audio.exe) and open it. The file isn't
code-signed yet, so Windows may show a "Windows protected your PC" message: choose
**More info**, then **Run anyway**.

**Linux** (64-bit PC, with PipeWire or PulseAudio):

| | Download | Updates |
|---|---|---|
| Debian 12+, Ubuntu 22.04+, Mint | the `.deb` from the [latest release](https://github.com/lucifer046/unison-audio/releases/latest), then `sudo apt install ./unison-audio_*.deb` | with `apt upgrade` |
| Arch, Omarchy, Manjaro | the [PKGBUILD](https://github.com/lucifer046/unison-audio/releases/latest/download/PKGBUILD) (commands below), or the AppImage | PKGBUILD: repeat the commands. AppImage: by itself |
| Any | [AppImage](https://github.com/lucifer046/unison-audio/releases/latest/download/unison-audio-x86_64.AppImage): make it executable and open it | by itself |
| Any | [.tar.gz](https://github.com/lucifer046/unison-audio/releases/latest/download/unison-audio-linux-x86_64.tar.gz): unpack anywhere | by itself |

On Arch, this builds the package and installs it with pacman:

```sh
mkdir unison-audio && cd unison-audio
curl -LO https://github.com/lucifer046/unison-audio/releases/latest/download/PKGBUILD
makepkg -si
```

The AppImage and .tar.gz look for a new version on GitHub once a day and switch to it the next
time you open them. `unison-audio --auto-update off` stops that; `--update` does it right away.

To build it yourself, install [Rust](https://rustup.rs) and run the line below. On Linux you also
need the PulseAudio and Fontconfig development files (`libpulse-dev libfontconfig-dev` on Debian,
`libpulse fontconfig` on Arch).

```sh
cargo build --release        # -> target/release/unison-audio (.exe on Windows)
```

## How to use

1. Connect your devices (plug in wired earphones, pair Bluetooth buds).
2. **Playing from** is where your computer plays sound normally (the system default).
   Its slider is its system volume; the speaker button mutes it.
3. Under **Also play on**, switch on every other device that should play too. It starts
   right away. The bell button plays a short test sound on that device.
4. If voices echo between devices, add **Delay** to the device that is *ahead*
   (the − / + buttons move it 10 ms at a time).

**Best sync with Bluetooth:** Bluetooth is usually 100–200 ms behind wired audio, and only
the extra devices can be delayed. So make the **Bluetooth device the system default**
(the sliders button opens sound settings), then add delay to the wired ones.

## Command line

```sh
unison-audio --list                       # show devices and their number
unison-audio --test                       # chime on every device
unison-audio --cli                        # mirror to every device, no window
unison-audio --cli --outputs 2,3 --delay 2=120 --volume 3=80
unison-audio --diag --tone                # health check of every output
```

## Good to know on Linux

- Laptop speakers and the headphone socket are usually **one** output that switches between the
  two, so they can't play at the same time. A USB or Bluetooth device next to them can.
- With classic **PulseAudio** (for example Ubuntu 22.04), turning down or muting the source usually
  turns down or mutes the other devices too. With **PipeWire**, used by current distros, each
  device's volume is independent. `pactl info` shows which one you have.
- Sound effects such as an equaliser stay active. Effects that play into another device are left
  out of the list, because mirroring to them would create an echo loop.

## Platform support

| Windows | Linux | macOS |
|---|---|---|
| Full support | Full support (PipeWire / PulseAudio) | Planned; will need a virtual device such as [BlackHole](https://github.com/ExistentialAudio/BlackHole) set as default output |

## What's new

See the [changelog](CHANGELOG.md) for everything that has changed.

## License

[MIT](LICENSE)
