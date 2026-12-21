"""
Modern Dark-Themed GUI for DualAudio Share
Provides an intuitive interface with device auto-detection, live audio meters,
delay compensation, and independent volume controls.
"""

import tkinter as tk
from tkinter import ttk, messagebox
import threading
import time
from audio_engine import (
    get_all_output_devices,
    auto_pair_devices,
    AudioMirrorEngine,
    play_test_tone
)

# Color Palette (Modern Cyber Dark)
BG_DARK = "#0d0f15"
BG_CARD = "#161922"
BG_CARD_LIGHT = "#1e2230"
ACCENT_INDIGO = "#6366f1"
ACCENT_EMERALD = "#10b981"
ACCENT_ROSE = "#f43f5e"
ACCENT_AMBER = "#f59e0b"
TEXT_WHITE = "#f8fafc"
TEXT_MUTED = "#94a3b8"
TEXT_DIM = "#64748b"
BORDER_COLOR = "#2a3142"

class DualAudioApp:
    def __init__(self, root):
        self.root = root
        self.root.title("DualAudio Share - Movie Audio Splitter")
        self.root.geometry("640x720")
        self.root.minsize(580, 680)
        self.root.configure(bg=BG_DARK)

        self.engine = None
        self.devices = []
        self.primary_dev = None
        self.companion_dev = None

        self._meter_running = False

        self._setup_styles()
        self._build_ui()
        self._refresh_device_list()

    def _setup_styles(self):
        style = ttk.Style()
        style.theme_use('clam')

        # Configure styles
        style.configure("TFrame", background=BG_DARK)
        style.configure("Card.TFrame", background=BG_CARD)
        style.configure("InnerCard.TFrame", background=BG_CARD_LIGHT)

        style.configure("TLabel", background=BG_DARK, foreground=TEXT_WHITE, font=("Segoe UI", 9))
        style.configure("Card.TLabel", background=BG_CARD, foreground=TEXT_WHITE, font=("Segoe UI", 9))
        style.configure("CardMuted.TLabel", background=BG_CARD, foreground=TEXT_MUTED, font=("Segoe UI", 8))
        style.configure("CardDim.TLabel", background=BG_CARD, foreground=TEXT_DIM, font=("Segoe UI", 8))

        style.configure("Title.TLabel", background=BG_DARK, foreground=TEXT_WHITE, font=("Segoe UI", 16, "bold"))
        style.configure("Subtitle.TLabel", background=BG_DARK, foreground=TEXT_MUTED, font=("Segoe UI", 9))

        style.configure("CardHeader.TLabel", background=BG_CARD, foreground=TEXT_WHITE, font=("Segoe UI", 11, "bold"))

        # Combobox style
        style.configure("TCombobox", fieldbackground=BG_CARD_LIGHT, background=BG_CARD, foreground=TEXT_WHITE, arrowcolor=TEXT_WHITE)
        style.map("TCombobox", fieldbackground=[('readonly', BG_CARD_LIGHT)], foreground=[('readonly', TEXT_WHITE)])

    def _build_ui(self):
        # Main container with padding
        main_frame = ttk.Frame(self.root, padding="16 12 16 16")
        main_frame.pack(fill=tk.BOTH, expand=True)

        # 1. Header
        header_frame = ttk.Frame(main_frame)
        header_frame.pack(fill=tk.X, pady=(0, 12))

        title_lbl = ttk.Label(header_frame, text="🎧 DualAudio Share", style="Title.TLabel")
        title_lbl.pack(anchor="w")

        sub_lbl = ttk.Label(
            header_frame,
            text="Play movies & media simultaneously across Bluetooth Earbuds and Wired Headphones.",
            style="Subtitle.TLabel"
        )
        sub_lbl.pack(anchor="w", pady=(2, 0))

        # 2. Devices Card
        dev_card = tk.Frame(main_frame, bg=BG_CARD, bd=1, relief=tk.SOLID, highlightbackground=BORDER_COLOR, highlightthickness=1)
        dev_card.pack(fill=tk.X, pady=(0, 12), ipady=8, ipadx=10)

        dev_title_frame = tk.Frame(dev_card, bg=BG_CARD)
        dev_title_frame.pack(fill=tk.X, padx=10, pady=(6, 8))

        tk.Label(dev_title_frame, text="Audio Devices", font=("Segoe UI", 11, "bold"), fg=TEXT_WHITE, bg=BG_CARD).pack(side=tk.LEFT)

        btn_refresh = tk.Button(
            dev_title_frame, text="🔄 Refresh", font=("Segoe UI", 8, "bold"),
            bg=BG_CARD_LIGHT, fg=TEXT_WHITE, activebackground=BORDER_COLOR, activeforeground=TEXT_WHITE,
            bd=0, padx=8, pady=3, cursor="hand2", command=self._refresh_device_list
        )
        btn_refresh.pack(side=tk.RIGHT)

        # Primary Device row
        p_frame = tk.Frame(dev_card, bg=BG_CARD)
        p_frame.pack(fill=tk.X, padx=10, pady=4)

        tk.Label(p_frame, text="1. Primary Device (Default Movie Sound)", font=("Segoe UI", 9, "bold"), fg=ACCENT_INDIGO, bg=BG_CARD).pack(anchor="w")
        self.primary_combo = ttk.Combobox(p_frame, state="readonly", font=("Segoe UI", 9))
        self.primary_combo.pack(fill=tk.X, pady=(2, 0))
        self.primary_combo.bind("<<ComboboxSelected>>", self._on_device_selection_change)

        # Swap button row
        swap_frame = tk.Frame(dev_card, bg=BG_CARD)
        swap_frame.pack(fill=tk.X, padx=10, pady=2)
        btn_swap = tk.Button(
            swap_frame, text="⇅ Swap Primary & Companion", font=("Segoe UI", 8),
            bg=BG_CARD, fg=TEXT_MUTED, activebackground=BG_CARD_LIGHT, activeforeground=TEXT_WHITE,
            bd=0, cursor="hand2", command=self._swap_devices
        )
        btn_swap.pack(anchor="center")

        # Companion Device row
        c_frame = tk.Frame(dev_card, bg=BG_CARD)
        c_frame.pack(fill=tk.X, padx=10, pady=4)

        tk.Label(c_frame, text="2. Companion Device (Mirrored for Friend)", font=("Segoe UI", 9, "bold"), fg=ACCENT_EMERALD, bg=BG_CARD).pack(anchor="w")
        self.companion_combo = ttk.Combobox(c_frame, state="readonly", font=("Segoe UI", 9))
        self.companion_combo.pack(fill=tk.X, pady=(2, 0))
        self.companion_combo.bind("<<ComboboxSelected>>", self._on_device_selection_change)

        # 3. Tuning & Adjustments Card
        tuning_card = tk.Frame(main_frame, bg=BG_CARD, bd=1, relief=tk.SOLID, highlightbackground=BORDER_COLOR, highlightthickness=1)
        tuning_card.pack(fill=tk.X, pady=(0, 12), ipady=8, ipadx=10)

        tk.Label(tuning_card, text="Audio Tuning & Synchronization", font=("Segoe UI", 11, "bold"), fg=TEXT_WHITE, bg=BG_CARD).pack(anchor="w", padx=10, pady=(6, 8))

        # Companion Volume Slider
        vol_frame = tk.Frame(tuning_card, bg=BG_CARD)
        vol_frame.pack(fill=tk.X, padx=10, pady=(0, 8))

        vol_hdr = tk.Frame(vol_frame, bg=BG_CARD)
        vol_hdr.pack(fill=tk.X)
        tk.Label(vol_hdr, text="Companion Volume:", font=("Segoe UI", 9), fg=TEXT_WHITE, bg=BG_CARD).pack(side=tk.LEFT)
        self.vol_val_lbl = tk.Label(vol_hdr, text="100%", font=("Segoe UI", 9, "bold"), fg=ACCENT_EMERALD, bg=BG_CARD)
        self.vol_val_lbl.pack(side=tk.RIGHT)

        self.vol_slider = tk.Scale(
            vol_frame, from_=0, to=150, orient=tk.HORIZONTAL,
            bg=BG_CARD, fg=TEXT_MUTED, activebackground=ACCENT_EMERALD,
            troughcolor=BG_CARD_LIGHT, highlightthickness=0, bd=0,
            showvalue=False, command=self._on_vol_change
        )
        self.vol_slider.set(100)
        self.vol_slider.pack(fill=tk.X, pady=(2, 0))

        # Delay Compensation Slider (Sync offset)
        delay_frame = tk.Frame(tuning_card, bg=BG_CARD)
        delay_frame.pack(fill=tk.X, padx=10, pady=(4, 6))

        delay_hdr = tk.Frame(delay_frame, bg=BG_CARD)
        delay_hdr.pack(fill=tk.X)
        tk.Label(delay_hdr, text="Bluetooth Delay Sync:", font=("Segoe UI", 9), fg=TEXT_WHITE, bg=BG_CARD).pack(side=tk.LEFT)
        self.delay_val_lbl = tk.Label(delay_hdr, text="0 ms", font=("Segoe UI", 9, "bold"), fg=ACCENT_AMBER, bg=BG_CARD)
        self.delay_val_lbl.pack(side=tk.RIGHT)

        self.delay_slider = tk.Scale(
            delay_frame, from_=0, to=350, orient=tk.HORIZONTAL,
            bg=BG_CARD, fg=TEXT_MUTED, activebackground=ACCENT_AMBER,
            troughcolor=BG_CARD_LIGHT, highlightthickness=0, bd=0,
            showvalue=False, command=self._on_delay_change
        )
        self.delay_slider.set(0)
        self.delay_slider.pack(fill=tk.X, pady=(2, 4))

        # Preset buttons for delay
        presets_frame = tk.Frame(delay_frame, bg=BG_CARD)
        presets_frame.pack(fill=tk.X)

        tk.Label(presets_frame, text="Quick Sync:", font=("Segoe UI", 8), fg=TEXT_DIM, bg=BG_CARD).pack(side=tk.LEFT, padx=(0, 4))

        for text, val in [("0ms (Direct)", 0), ("60ms (Low Latency)", 60), ("120ms (Avg BT)", 120), ("180ms (TWS)", 180)]:
            btn = tk.Button(
                presets_frame, text=text, font=("Segoe UI", 7),
                bg=BG_CARD_LIGHT, fg=TEXT_MUTED, activebackground=BORDER_COLOR, activeforeground=TEXT_WHITE,
                bd=0, padx=6, pady=2, cursor="hand2",
                command=lambda v=val: self._set_delay_preset(v)
            )
            btn.pack(side=tk.LEFT, padx=2)

        # 4. Live VU Peak Meter
        meter_card = tk.Frame(main_frame, bg=BG_CARD, bd=1, relief=tk.SOLID, highlightbackground=BORDER_COLOR, highlightthickness=1)
        meter_card.pack(fill=tk.X, pady=(0, 12), ipady=6, ipadx=10)

        meter_hdr = tk.Frame(meter_card, bg=BG_CARD)
        meter_hdr.pack(fill=tk.X, padx=10, pady=(4, 4))
        tk.Label(meter_hdr, text="Live Audio Stream Meter", font=("Segoe UI", 10, "bold"), fg=TEXT_WHITE, bg=BG_CARD).pack(side=tk.LEFT)
        self.meter_status_lbl = tk.Label(meter_hdr, text="Idle", font=("Segoe UI", 8), fg=TEXT_DIM, bg=BG_CARD)
        self.meter_status_lbl.pack(side=tk.RIGHT)

        # Canvas for Left and Right channels
        self.meter_canvas = tk.Canvas(meter_card, height=36, bg=BG_CARD_LIGHT, highlightthickness=0)
        self.meter_canvas.pack(fill=tk.X, padx=10, pady=(2, 6))

        # 5. Action Buttons Frame
        btn_frame = tk.Frame(main_frame, bg=BG_DARK)
        btn_frame.pack(fill=tk.X, pady=(4, 8))

        self.btn_toggle = tk.Button(
            btn_frame, text="▶  START DUAL AUDIO", font=("Segoe UI", 11, "bold"),
            bg=ACCENT_INDIGO, fg="#ffffff", activebackground="#4f46e5", activeforeground="#ffffff",
            bd=0, pady=10, cursor="hand2", command=self._toggle_audio_stream
        )
        self.btn_toggle.pack(fill=tk.X, pady=(0, 6))

        aux_btn_frame = tk.Frame(btn_frame, bg=BG_DARK)
        aux_btn_frame.pack(fill=tk.X)

        self.btn_chime = tk.Button(
            aux_btn_frame, text="🔔 Test Sound Chime (Both Devices)", font=("Segoe UI", 9),
            bg=BG_CARD, fg=TEXT_WHITE, activebackground=BG_CARD_LIGHT, activeforeground=TEXT_WHITE,
            bd=1, relief=tk.SOLID, pady=6, cursor="hand2", command=self._play_test_chime
        )
        self.btn_chime.pack(fill=tk.X)

        # 6. Status text
        self.status_lbl = tk.Label(
            main_frame,
            text="Ready. Play your movie in VLC, Chrome, or any media player.",
            font=("Segoe UI", 8), fg=TEXT_MUTED, bg=BG_DARK
        )
        self.status_lbl.pack(anchor="w", pady=(6, 0))

        # Start periodic GUI meter update
        self._schedule_meter_update()

    def _refresh_device_list(self):
        try:
            self.devices = get_all_output_devices()
        except Exception as e:
            messagebox.showerror("Audio Device Error", f"Failed to scan audio devices:\n{e}")
            return

        if not self.devices:
            messagebox.showwarning("No Devices", "No audio output devices detected!")
            return

        device_names = [d.display_name for d in self.devices]
        self.primary_combo['values'] = device_names
        self.companion_combo['values'] = device_names

        # Auto-pair devices
        p_dev, c_dev = auto_pair_devices(self.devices)
        if p_dev:
            self.primary_dev = p_dev
            idx = self.devices.index(p_dev)
            self.primary_combo.current(idx)

        if c_dev:
            self.companion_dev = c_dev
            idx = self.devices.index(c_dev)
            self.companion_combo.current(idx)
        elif len(self.devices) > 1:
            # Fallback to second device
            self.companion_dev = self.devices[1]
            self.companion_combo.current(1)

        self.status_lbl.config(
            text=f"Auto-paired: {self.primary_dev.name if self.primary_dev else 'N/A'} + {self.companion_dev.name if self.companion_dev else 'N/A'}"
        )

    def _on_device_selection_change(self, event=None):
        p_idx = self.primary_combo.current()
        c_idx = self.companion_combo.current()

        if 0 <= p_idx < len(self.devices):
            self.primary_dev = self.devices[p_idx]
        if 0 <= c_idx < len(self.devices):
            self.companion_dev = self.devices[c_idx]

        if self.primary_dev and self.companion_dev and self.primary_dev.id == self.companion_dev.id:
            self.status_lbl.config(
                text="⚠️ Warning: Primary and Companion are set to the same device!",
                fg=ACCENT_AMBER
            )
        else:
            self.status_lbl.config(
                text="Devices configured. Press 'Start Dual Audio' to mirror sound.",
                fg=TEXT_MUTED
            )

    def _swap_devices(self):
        p_idx = self.primary_combo.current()
        c_idx = self.companion_combo.current()
        self.primary_combo.current(c_idx)
        self.companion_combo.current(p_idx)
        self._on_device_selection_change()

    def _on_vol_change(self, val):
        vol_pct = int(val)
        self.vol_val_lbl.config(text=f"{vol_pct}%")
        if self.engine:
            self.engine.set_volume(vol_pct / 100.0)

    def _on_delay_change(self, val):
        ms = int(val)
        self.delay_val_lbl.config(text=f"{ms} ms")
        if self.engine:
            self.engine.set_delay_ms(ms)

    def _set_delay_preset(self, ms):
        self.delay_slider.set(ms)
        self._on_delay_change(ms)

    def _toggle_audio_stream(self):
        if self.engine and self.engine.is_running:
            self._stop_audio_stream()
        else:
            self._start_audio_stream()

    def _start_audio_stream(self):
        if not self.primary_dev or not self.companion_dev:
            messagebox.showwarning("Selection Missing", "Please select both a Primary and Companion audio device.")
            return

        if self.primary_dev.id == self.companion_dev.id:
            messagebox.showwarning("Identical Devices", "Please choose two different devices for audio sharing.")
            return

        self.engine = AudioMirrorEngine(
            primary_device=self.primary_dev,
            companion_device=self.companion_dev,
            samplerate=48000,
            blocksize=1024
        )

        vol_pct = int(self.vol_slider.get())
        delay_ms = int(self.delay_slider.get())
        self.engine.set_volume(vol_pct / 100.0)
        self.engine.set_delay_ms(delay_ms)

        try:
            self.engine.start()
        except Exception as e:
            messagebox.showerror("Audio Engine Error", f"Failed to start audio mirror stream:\n{e}")
            return

        self.btn_toggle.config(
            text="⏹  STOP DUAL AUDIO",
            bg=ACCENT_ROSE,
            activebackground="#e11d48"
        )
        self.meter_status_lbl.config(text="● Active Streaming", fg=ACCENT_EMERALD)
        self.status_lbl.config(
            text=f"🟢 Streaming actively! Mirroring from '{self.primary_dev.name}' to '{self.companion_dev.name}'.",
            fg=ACCENT_EMERALD
        )

        # Disable device selection while streaming
        self.primary_combo.config(state="disabled")
        self.companion_combo.config(state="disabled")

    def _stop_audio_stream(self):
        if self.engine:
            self.engine.stop()
            self.engine = None

        self.btn_toggle.config(
            text="▶  START DUAL AUDIO",
            bg=ACCENT_INDIGO,
            activebackground="#4f46e5"
        )
        self.meter_status_lbl.config(text="Idle", fg=TEXT_DIM)
        self.status_lbl.config(
            text="Audio mirror stopped. Ready to start anytime.",
            fg=TEXT_MUTED
        )

        self.primary_combo.config(state="readonly")
        self.companion_combo.config(state="readonly")
        self._clear_meter()

    def _play_test_chime(self):
        devices = []
        if self.primary_dev:
            devices.append(self.primary_dev)
        if self.companion_dev and self.companion_dev.id != (self.primary_dev.id if self.primary_dev else ""):
            devices.append(self.companion_dev)

        if not devices:
            messagebox.showinfo("No Devices", "No devices selected for test tone.")
            return

        self.status_lbl.config(text="🔔 Playing test chime on both devices...", fg=ACCENT_AMBER)
        threading.Thread(target=self._run_chime_thread, args=(devices,), daemon=True).start()

    def _run_chime_thread(self, devices):
        play_test_tone(devices)
        self.root.after(0, lambda: self.status_lbl.config(
            text="Test chime complete! If you heard it on both devices, you are all set.",
            fg=TEXT_WHITE
        ))

    def _clear_meter(self):
        self.meter_canvas.delete("all")

    def _schedule_meter_update(self):
        self._update_meter()
        self.root.after(40, self._schedule_meter_update)  # ~25 FPS

    def _update_meter(self):
        self.meter_canvas.delete("all")
        width = self.meter_canvas.winfo_width()
        height = self.meter_canvas.winfo_height()

        if width <= 1:
            return

        if self.engine and self.engine.is_running:
            left_rms, right_rms = self.engine.get_meter_levels()
        else:
            left_rms, right_rms = 0.0, 0.0

        bar_h = (height - 8) // 2

        # Draw Left Channel
        self._draw_bar(4, 2, width - 8, bar_h, left_rms, "L")
        # Draw Right Channel
        self._draw_bar(4, 4 + bar_h, width - 8, bar_h, right_rms, "R")

    def _draw_bar(self, x, y, w, h, level, label):
        # Background slot
        self.meter_canvas.create_rectangle(x, y, x + w, y + h, fill="#12151e", outline="")
        
        # Label
        self.meter_canvas.create_text(x + 10, y + h // 2, text=label, fill=TEXT_MUTED, font=("Segoe UI", 7, "bold"))

        bar_start_x = x + 24
        bar_max_w = w - 30
        fill_w = int(max(0.0, min(1.0, level)) * bar_max_w)

        if fill_w > 0:
            color = ACCENT_EMERALD
            if level > 0.75:
                color = ACCENT_ROSE
            elif level > 0.5:
                color = ACCENT_AMBER

            self.meter_canvas.create_rectangle(
                bar_start_x, y + 2, bar_start_x + fill_w, y + h - 2,
                fill=color, outline=""
            )

    def on_close(self):
        self._stop_audio_stream()
        self.root.destroy()


def run_gui():
    root = tk.Tk()
    app = DualAudioApp(root)
    root.protocol("WM_DELETE_WINDOW", app.on_close)
    root.mainloop()

if __name__ == "__main__":
    run_gui()
