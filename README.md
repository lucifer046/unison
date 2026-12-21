# Unison

Play your computer's sound on **several outputs at the same time**: wired earphones,
Bluetooth earbuds, speakers, a TV over HDMI. Watch a movie with friends, each on their
own earphones.

A single small program (about 12 MB, about 40 MB of RAM). Nothing to install.

## What it does

- Lists **every output device** on your computer and keeps the list up to date as you
  plug in or pair devices.
- Switch on any number of them and they play together right away. **Pause** stops all of them.
- **Per-device volume** (the same as the system volume mixer) and **per-device delay**, so
  Bluetooth and wired line up.
- Devices stay **locked together**: tiny clock differences between devices are corrected
  continuously, so they don't drift apart during a long movie.
- A live level meter on each device, and a clear message when one is unavailable.
- Works with any app (browser, VLC, Netflix, games). No drivers or virtual cables on Windows.
- Remembers your choices: devices you left on play again next time.
- Dark and light themes.

## Run

**Windows:** [download `unison.exe`](https://github.com/lucifer046/unison/releases/latest/download/unison.exe) and open it. The file isn't
code-signed yet, so Windows may show a "Windows protected your PC" message: choose
**More info**, then **Run anyway**.

To build it yourself, install [Rust](https://rustup.rs) and run:

```sh
cargo build --release        # -> target/release/unison.exe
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
unison --list                       # show devices and their number
unison --test                       # chime on every device
unison --cli                        # mirror to every device, no window
unison --cli --outputs 2,3 --delay 2=120 --volume 3=80
unison --diag --tone                # health check of every output
```

## Platform support

| Windows | Linux | macOS |
|---|---|---|
| Full support | Coming next (PulseAudio / PipeWire) | Planned; will need a virtual device such as [BlackHole](https://github.com/ExistentialAudio/BlackHole) set as default output |

## What's new

See the [changelog](CHANGELOG.md) for everything that has changed.

## License

[MIT](LICENSE)
