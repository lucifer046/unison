"""
Audio Engine for Multi-Device Audio Sharing
Handles device detection (Bluetooth vs Wired), WASAPI loopback capture,
and ultra-low latency audio streaming to multiple output devices simultaneously.
"""

import time
import queue
import threading
import re
import numpy as np
import soundcard as sc

BLUETOOTH_KEYWORDS = [
    'bluetooth', 'bt', 'buds', 'airpods', 'tws', 'wireless', 'wh-', 'wf-',
    'galaxy', 'realme', 'boat', 'noise', 'boult', 'jbl', 'sony', 'oneplus',
    'oppo', 'vivo', 'soundcore', 'anker', 'edifier', 'sennheiser', 'freebuds'
]

WIRED_KEYWORDS = [
    'realtek', 'conexant', 'high definition audio', 'headphones',
    '3.5mm', 'jack', 'analog', 'cirrus', 'idtw', 'synaptics'
]

class AudioDevice:
    def __init__(self, raw_speaker, is_default=False):
        self.raw_speaker = raw_speaker
        self.id = str(raw_speaker.id)
        self.name = raw_speaker.name
        self.is_default = is_default
        self.is_bluetooth = self._check_is_bluetooth()
        self.is_wired = self._check_is_wired()
        
    def _check_is_bluetooth(self):
        name_lower = self.name.lower()
        return any(kw in name_lower for kw in BLUETOOTH_KEYWORDS)
        
    def _check_is_wired(self):
        if self.is_bluetooth:
            return False
        name_lower = self.name.lower()
        return any(kw in name_lower for kw in WIRED_KEYWORDS)

    @property
    def badge(self):
        if self.is_bluetooth:
            return "[Bluetooth Earbuds]"
        elif self.is_wired:
            return "[Wired / 3.5mm Jack]"
        elif "speaker" in self.name.lower():
            return "[Built-in Speakers]"
        return "[Audio Output]"

    @property
    def display_name(self):
        default_tag = " (Current Default)" if self.is_default else ""
        return f"{self.badge} {self.name}{default_tag}"

    def __repr__(self):
        return f"<AudioDevice: {self.display_name}>"


def get_all_output_devices():
    """Scans and returns categorized list of audio output devices."""
    speakers = sc.all_speakers()
    default_speaker = None
    try:
        default_speaker = sc.default_speaker()
    except Exception:
        pass

    devices = []
    for spk in speakers:
        is_def = (default_speaker is not None and spk.id == default_speaker.id)
        devices.append(AudioDevice(spk, is_default=is_def))
    return devices


def auto_pair_devices(devices=None):
    """
    Intelligently pairs:
      - Primary Device: whatever is currently default (or Wired Headphones if available)
      - Companion Device: Bluetooth Earbuds (or a secondary output)
    """
    if devices is None:
        devices = get_all_output_devices()

    if not devices:
        return None, None

    default_dev = next((d for d in devices if d.is_default), devices[0])
    
    # Check for bluetooth device
    bt_device = next((d for d in devices if d.is_bluetooth and d.id != default_dev.id), None)
    wired_device = next((d for d in devices if d.is_wired and d.id != default_dev.id), None)
    other_device = next((d for d in devices if d.id != default_dev.id), None)

    if default_dev.is_bluetooth:
        # Default is already Bluetooth -> pair with wired or other device
        companion = wired_device or other_device
        return default_dev, companion
    else:
        # Default is Wired/Speakers -> pair with Bluetooth
        companion = bt_device or other_device
        return default_dev, companion


class AudioMirrorEngine:
    """
    Captures system audio via WASAPI Loopback from the Primary device
    and streams it with minimal latency to the Companion (Mirror) device.
    Supports volume scaling, delay compensation, and real-time RMS metering.
    """
    def __init__(self, primary_device, companion_device, samplerate=48000, blocksize=1024):
        self.primary_device = primary_device
        self.companion_device = companion_device
        self.samplerate = samplerate
        self.blocksize = blocksize

        self.companion_volume = 1.0  # 0.0 to 2.0
        self.delay_ms = 0            # Latency compensation in milliseconds
        self.is_running = False

        self._stop_event = threading.Event()
        self._capture_thread = None
        self._playback_thread = None
        self._audio_queue = queue.Queue(maxsize=100)

        # Real-time meter levels (0.0 to 1.0)
        self.meter_level_left = 0.0
        self.meter_level_right = 0.0
        self.meter_lock = threading.Lock()

        # Ring buffer for delay compensation
        self._delay_buffer = None
        self._delay_buf_pos = 0

    def start(self):
        if self.is_running:
            return
        self.is_running = True
        self._stop_event.clear()

        # Reset audio queue
        while not self._audio_queue.empty():
            try:
                self._audio_queue.get_nowait()
            except queue.Empty:
                break

        self._capture_thread = threading.Thread(target=self._capture_worker, daemon=True)
        self._playback_thread = threading.Thread(target=self._playback_worker, daemon=True)

        self._capture_thread.start()
        self._playback_thread.start()

    def stop(self):
        self.is_running = False
        self._stop_event.set()
        if self._capture_thread and self._capture_thread.is_alive():
            self._capture_thread.join(timeout=1.0)
        if self._playback_thread and self._playback_thread.is_alive():
            self._playback_thread.join(timeout=1.0)
        with self.meter_lock:
            self.meter_level_left = 0.0
            self.meter_level_right = 0.0

    def set_volume(self, vol):
        """Set companion volume between 0.0 and 2.0."""
        self.companion_volume = max(0.0, min(2.0, float(vol)))

    def set_delay_ms(self, ms):
        """Set audio delay in ms (to compensate for Bluetooth latency)."""
        self.delay_ms = max(0, min(1000, int(ms)))

    def get_meter_levels(self):
        """Returns (left, right) RMS levels in range 0.0 to 1.0."""
        with self.meter_lock:
            return self.meter_level_left, self.meter_level_right

    def _capture_worker(self):
        """Loopback recorder thread capturing primary device audio."""
        try:
            loopback_mic = sc.get_microphone(id=self.primary_device.id, include_loopback=True)
        except Exception:
            try:
                loopback_mic = sc.default_microphone(include_loopback=True)
            except Exception as e:
                print(f"[Error] Failed to initialize loopback microphone: {e}")
                self.is_running = False
                return

        with loopback_mic.recorder(samplerate=self.samplerate, channels=2, blocksize=self.blocksize) as rec:
            while not self._stop_event.is_set():
                try:
                    data = rec.record(numframes=self.blocksize)
                except Exception as e:
                    if not self._stop_event.is_set():
                        print(f"[Loopback Warning] Record glitch: {e}")
                    continue

                # Calculate RMS for visualizer meters
                if len(data) > 0:
                    left_rms = float(np.sqrt(np.mean(data[:, 0] ** 2)))
                    right_rms = float(np.sqrt(np.mean(data[:, 1] ** 2)))
                    with self.meter_lock:
                        # Smooth decay
                        self.meter_level_left = max(left_rms * 2.5, self.meter_level_left * 0.85)
                        self.meter_level_right = max(right_rms * 2.5, self.meter_level_right * 0.85)

                # Push to queue with drop-oldest mechanism to avoid latency drift
                try:
                    self._audio_queue.put_nowait(data)
                except queue.Full:
                    try:
                        self._audio_queue.get_nowait()
                    except queue.Empty:
                        pass
                    self._audio_queue.put_nowait(data)

    def _playback_worker(self):
        """Companion device playback thread."""
        target_spk = self.companion_device.raw_speaker
        delay_frames_prev = 0

        with target_spk.player(samplerate=self.samplerate, channels=2, blocksize=self.blocksize) as play:
            while not self._stop_event.is_set() or not self._audio_queue.empty():
                try:
                    data = self._audio_queue.get(timeout=0.1)
                except queue.Empty:
                    continue

                # Apply volume multiplier
                if self.companion_volume != 1.0:
                    data = data * self.companion_volume

                # Apply delay if set (delay compensation buffer)
                delay_ms = self.delay_ms
                if delay_ms > 0:
                    delay_samples = int((delay_ms / 1000.0) * self.samplerate)
                    if self._delay_buffer is None or len(self._delay_buffer) != delay_samples:
                        self._delay_buffer = np.zeros((delay_samples, 2), dtype=np.float32)
                        self._delay_buf_pos = 0

                    # Write new data to delay buffer and read delayed data
                    out_chunk = np.empty_like(data)
                    for i in range(len(data)):
                        out_chunk[i] = self._delay_buffer[self._delay_buf_pos]
                        self._delay_buffer[self._delay_buf_pos] = data[i]
                        self._delay_buf_pos = (self._delay_buf_pos + 1) % len(self._delay_buffer)
                    data = out_chunk

                # Clip to prevent distortion
                data = np.clip(data, -1.0, 1.0)

                try:
                    play.play(data)
                except Exception as e:
                    if not self._stop_event.is_set():
                        print(f"[Playback Warning] Audio write glitch: {e}")


def play_test_tone(devices, duration=0.4, freq=440.0):
    """
    Plays a short pleasant test chime across the specified devices
    so the user and friends can confirm audio works on both pairs.
    """
    samplerate = 48000
    t = np.linspace(0, duration, int(samplerate * duration), endpoint=False)
    # Pleasant bell-like decay envelope
    envelope = np.exp(-5 * t / duration)
    wave = 0.25 * envelope * np.sin(2 * np.pi * freq * t)
    stereo = np.column_stack((wave, wave)).astype(np.float32)

    def _play_on_spk(spk):
        try:
            with spk.raw_speaker.player(samplerate=samplerate, channels=2) as p:
                p.play(stereo)
        except Exception as e:
            print(f"[Test Tone Error] Failed on {spk.name}: {e}")

    threads = []
    for d in devices:
        if d:
            t_thread = threading.Thread(target=_play_on_spk, args=(d,))
            threads.append(t_thread)
            t_thread.start()

    for t_thread in threads:
        t_thread.join(timeout=1.5)
