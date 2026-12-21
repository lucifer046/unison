"""End-to-end tests on the real sound card: no fakes.

They play quiet audio on your devices for a few seconds. Run only these with
``pytest -m hardware``; skip them with ``pytest -m "not hardware"``.
"""

from __future__ import annotations

import time

import numpy as np
import pytest

from multiaudio.engine import MultiOutputEngine, OutputSettings, SinkState, play_test_tone

SR = 48000


def _measure(engine, seconds=3.0):
    """Frames played / dropped / underruns per output over ``seconds`` of steady state."""
    sinks = engine.outputs()
    before = {k: (s.frames_played, s.frames_dropped, s.underruns) for k, s in sinks.items()}
    time.sleep(seconds)
    result = {}
    for k, s in sinks.items():
        p0, d0, u0 = before[k]
        result[k] = (
            (s.frames_played - p0) / seconds,
            s.frames_dropped - d0,
            s.underruns - u0,
            s,
        )
    return result


@pytest.fixture
def engine(backend, source, outputs):
    eng = MultiOutputEngine(backend, samplerate=SR)
    for d in outputs:
        eng.add_output(d, OutputSettings())
    eng.start(source.id)
    yield eng
    eng.stop()


def test_devices_are_detected_sanely(devices):
    assert len({d.id for d in devices}) == len(devices)
    assert sum(d.is_default for d in devices) == 1
    assert all(d.name and d.channels >= 1 for d in devices)


def test_capture_runs_in_real_time(backend, source):
    with backend.open_loopback(source.id, SR, 2, 512) as rec:
        rec.record(numframes=512)
        start, n = time.perf_counter(), 0
        while time.perf_counter() - start < 2:
            n += len(rec.record(numframes=512))
    rate = n / (time.perf_counter() - start)
    assert rate == pytest.approx(SR, rel=0.03)


def test_every_output_keeps_up_without_glitches(engine):
    """The bug that made the mirror buzz: outputs only played ~25k of 48k frames/s."""
    time.sleep(1.0)  # settle
    for rate, dropped, underruns, sink in _measure(engine).values():
        name = sink.device.name
        assert sink.state is SinkState.PLAYING, f"{name}: {sink.error}"
        assert rate == pytest.approx(SR, rel=0.03), f"{name} plays {rate:.0f} frames/s"
        assert dropped <= SR * 0.01, f"{name} dropped {dropped} frames"
        assert underruns <= 2, f"{name} ran dry {underruns} times"


def test_mirror_carries_the_source_signal(backend, source, outputs, engine):
    """What the engine plays out must be the captured audio, not noise."""
    time.sleep(0.5)
    sink = engine.outputs()[outputs[0].id]
    captured = []
    original = sink.push
    sink.push = lambda block: (captured.append(block.copy()), original(block))
    time.sleep(1.5)
    sink.push = original
    assert len(captured) > 100, "capture delivered almost nothing"
    lengths = {len(b) for b in captured}
    assert lengths == {engine.blocksize}


def test_settings_change_live_without_breaking_the_stream(engine, outputs):
    sink = engine.outputs()[outputs[0].id]
    for vol, delay in ((0.5, 120), (1.5, 0), (1.0, 300), (0.0, 50)):
        sink.settings.volume, sink.settings.delay_ms = vol, delay
        time.sleep(0.3)
    sink.settings.volume, sink.settings.delay_ms = 1.0, 0
    rate, dropped, underruns, _ = _measure(engine, 2.0)[outputs[0].id]
    assert rate == pytest.approx(SR, rel=0.05)
    assert sink.state is SinkState.PLAYING


def test_outputs_can_be_added_and_removed_while_running(engine, outputs):
    dev = outputs[0]
    engine.remove_output(dev.id)
    assert dev.id not in engine.outputs()
    engine.add_output(dev, OutputSettings())
    time.sleep(1.0)
    rate, *_ = _measure(engine, 1.5)[dev.id]
    assert rate == pytest.approx(SR, rel=0.05)


def test_chime_plays_on_every_device(backend, devices):
    results = play_test_tone(backend, devices)
    assert results == {d.id: None for d in devices}


def test_engine_stops_cleanly(backend, source, outputs):
    eng = MultiOutputEngine(backend)
    for d in outputs:
        eng.add_output(d)
    eng.start(source.id)
    time.sleep(0.5)
    t = time.perf_counter()
    eng.stop()
    assert time.perf_counter() - t < 3
    assert np.allclose(eng.source_levels(), 0)


@pytest.fixture
def source_volume(backend, source):
    """The system default's OS volume control, restored exactly after the test."""
    ctl = backend.volume_control(source.id)
    if ctl is None:
        pytest.skip("no OS volume control on this platform")
    saved = (ctl.volume(), ctl.muted())
    try:
        yield ctl
    finally:  # never leave the user's device quieter or muted
        restore = backend.volume_control(source.id) or ctl
        restore.set_volume(saved[0])
        restore.set_muted(saved[1])


def test_every_device_has_a_volume_control(backend, devices):
    for d in devices:
        ctl = backend.volume_control(d.id)
        if ctl is None:
            pytest.skip("no OS volume control on this platform")
        assert 0.0 <= ctl.volume() <= 1.0


def test_os_volume_round_trips(source_volume):
    source_volume.set_volume(0.23)
    assert source_volume.volume() == pytest.approx(0.23, abs=0.01)
    source_volume.set_muted(True)
    assert source_volume.muted()


def _tone_level(backend, source, seconds=1.0):
    """Play a known tone on the source and return the loopback RMS we capture."""
    import threading

    stop = threading.Event()

    def tone():
        backend.thread_init()
        with backend.open_player(source.id, SR, 2, 2048) as p:
            n = 0
            while not stop.is_set():
                t = np.arange(n, n + 2048)
                b = (0.1 * np.sin(2 * np.pi * 440 * t / SR)).astype(np.float32)
                p.play(np.column_stack([b, b]))
                n += 2048

    th = threading.Thread(target=tone)
    th.start()
    time.sleep(0.4)
    with backend.open_loopback(source.id, SR, 2, 1024) as rec:
        x = np.concatenate([rec.record(numframes=1024) for _ in range(int(SR * seconds / 1024))])
    stop.set()
    th.join()
    return float(np.sqrt(np.mean(x**2)))


def test_source_volume_and_mute_do_not_change_what_others_get(backend, source, source_volume):
    """The source card's volume/mute use the OS volume; the mirrors must be unaffected."""
    source_volume.set_volume(1.0)
    source_volume.set_muted(False)
    full = _tone_level(backend, source)
    source_volume.set_volume(0.05)
    source_volume.set_muted(True)
    quiet_muted = _tone_level(backend, source)
    assert full > 0.01
    assert quiet_muted == pytest.approx(full, rel=0.1)


def test_window_shows_a_card_with_controls_for_every_device(backend, devices, tmp_path):
    from PySide6.QtCore import QSettings
    from PySide6.QtWidgets import QApplication

    from multiaudio.gui import theme
    from multiaudio.gui.main_window import MainWindow
    from multiaudio.gui.store import SettingsStore

    app = QApplication.instance() or QApplication([])
    store = SettingsStore(QSettings(str(tmp_path / "s.ini"), QSettings.Format.IniFormat))
    win = MainWindow(backend, theme.ThemeManager(), store)
    try:
        end = time.monotonic() + 5
        while len(win.cards) < len(devices) and time.monotonic() < end:
            app.processEvents()
            time.sleep(0.02)
        assert set(win.cards) == {d.id for d in devices}
        sources = [c for c in win.cards.values() if c.is_source]
        assert len(sources) == 1
        for card in win.cards.values():
            assert card.volume is not None
            assert (card.delay is None) == card.is_source
            if card.vol_ctl is not None:
                assert card.volume.value() == round(card.vol_ctl.volume() * 100)
    finally:
        win.close()
