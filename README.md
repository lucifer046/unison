# 🎧 DualAudio Share - Multi-Earphone Audio Splitter

Play movie audio simultaneously across your **Bluetooth Earbuds** and **Wired Earphones** on Windows so you and your friends can watch movies together without sharing a single earpiece!

---

## 🚀 Features

- **Automated Device Detection**: Automatically identifies which devices are Bluetooth earbuds (e.g., *realme Buds T310*, *AirPods*, *Galaxy Buds*) vs. 3.5mm wired earphones / speakers (*Realtek Audio*).
- **Universal Compatibility**: Works with **any** video player or streaming site (**Netflix, VLC, Chrome, Prime Video, YouTube, MPC-HC, Stremio, etc.**) by mirroring Windows WASAPI system loopback audio directly. No virtual audio cables or third-party drivers needed!
- **Zero Latency Loopback & Bluetooth Sync Compensation**:
  - Bluetooth audio transmission has a small natural hardware buffer delay (~60ms to 180ms depending on codec).
  - DualAudio Share includes a **Bluetooth Delay Sync slider** so both of you hear dialogue with zero echo!
- **Independent Volume Control**: Your friend can adjust their volume independently (0% to 150%) directly from the app.
- **Real-Time VU Audio Meter**: Visual green/yellow/red audio meter shows that sound is actively streaming from your movie.
- **One-Click Sound Chime**: Play a test bell tone on both earphones simultaneously before starting the movie.
- **Modern Dark GUI & CLI Modes**: Clean dark graphical interface or lightweight terminal console mode.

---

## 🛠️ Requirements & Installation

1. Make sure Python 3.8+ is installed.
2. Install the required dependencies:
   ```bash
   pip install -r requirements.txt
   ```

---

## 🎬 How to Use

### Option 1: Double-Click Launcher (Windows)
Simply double-click `run.bat` in the project folder to open the GUI.

### Option 2: Run via Terminal
```bash
python main.py
```

### Option 3: Command-Line (CLI) Mode
If you prefer running inside your terminal:
```bash
python main.py --cli
```

### Option 4: Inspect Detected Devices
```bash
python main.py --list
```

---

## 🍿 Quick Movie Watching Guide

1. **Connect your earphones**:
   - Plug in your wired earphones to the 3.5mm audio jack.
   - Connect your Bluetooth earbuds via Windows Bluetooth settings.
2. **Launch DualAudio Share**:
   - Run `python main.py` or double-click `run.bat`.
   - The app will automatically assign:
     - **Primary Device**: Your Wired Headphones (or default sound output).
     - **Companion Device**: Your Bluetooth Earbuds.
3. **Test Sound**:
   - Click **"🔔 Test Sound Chime"** to confirm both you and your friend hear the test chime.
4. **Start Dual Audio**:
   - Click **"▶ START DUAL AUDIO"**.
5. **Play Your Movie**:
   - Open your favorite movie in **VLC, Netflix, Prime Video, Chrome, or Windows Media Player**.
   - If there is a slight echo between the wired and Bluetooth earbuds, adjust the **Bluetooth Delay Sync** slider (typically ~100–140ms for standard Bluetooth) until the voices sync up!
