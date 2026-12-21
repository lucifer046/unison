# Multi Audio

Play your computer's sound on **several outputs at the same time**: wired earphones,
Bluetooth earbuds, speakers, a TV over HDMI. Watch a movie with friends, each on their
own earphones.

## What it does

- Lists **every output device** on your computer and keeps the list up to date as you
  plug in or pair devices.
- Flip the switch on any number of them and press **Start mirroring**. They all play together.
- **Per-device volume** and **per-device delay** so Bluetooth and wired line up.
- Live level meters and a status for each device (Playing / Connecting / Unavailable).
- Works with any app (browser, VLC, Netflix, games). No drivers or virtual cables on Windows.
- Remembers your choices. Turn your buds back on and they rejoin automatically.
- Dark and light themes.

## Install & run

Needs Python 3.10 or newer.

**Windows:** double-click `run.bat`. The first run installs what it needs.

**Linux / macOS:** `./run.sh`

Or manually:

```sh
python -m venv .venv
.venv/Scripts/python -m pip install -r requirements.txt   # Linux/mac: .venv/bin/python
.venv/Scripts/python -m multiaudio
```

## How to use

1. Connect your devices (plug in wired earphones, pair Bluetooth buds).
2. The **Source** card shows your system default output. Your OS plays there directly.
3. Under **Outputs**, switch on every other device that should play too.
4. Press **Start mirroring**, then play your movie.
5. If voices echo between devices, adjust **Delay** on the device that is *ahead*.

**Best sync with Bluetooth:** Bluetooth is usually 100–200 ms behind wired audio, and only
the mirrored outputs can be delayed. So make the **Bluetooth device the system default**
(the app has a button for sound settings), then add delay to the wired ones.

## Command line

```sh
python -m multiaudio --list                       # show devices and their index
python -m multiaudio --test                       # chime on every device
python -m multiaudio --cli                        # mirror to all devices, no GUI
python -m multiaudio --cli --outputs 1,2 --delay 2=120 --volume 1=80
```

## Platform support

| Windows | Linux | macOS |
|---|---|---|
| Full support | PulseAudio / PipeWire (being tested) | Needs a virtual device such as [BlackHole](https://github.com/ExistentialAudio/BlackHole) set as default output |
