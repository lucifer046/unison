import numpy as np

from multiaudio.dsp import DelayLine, GainRamp, LevelMeter, ensure_channels, make_test_tone


def blk(values, ch=2):
    return np.repeat(np.asarray(values, np.float32)[:, None], ch, axis=1)


def test_ensure_channels():
    mono = np.ones((4, 1), np.float32)
    assert ensure_channels(mono, 2).shape == (4, 2)
    assert ensure_channels(np.ones(4, np.float32), 2).shape == (4, 2)
    assert ensure_channels(np.ones((4, 2), np.float32), 1).shape == (4, 1)
    assert ensure_channels(np.ones((4, 6), np.float32), 2).shape == (4, 2)


def test_delay_line_delays_and_changes_without_reset():
    d = DelayLine(channels=2, delay_frames=3)
    out = d.process(blk([1, 2, 3, 4, 5]))
    assert out[:, 0].tolist() == [0, 0, 0, 1, 2]
    d.set_delay_frames(1)  # shrink: skip ahead, keep audio flowing
    out = d.process(blk([6, 7, 8]))
    assert out[:, 0].tolist() == [5, 6, 7]
    d.set_delay_frames(0)
    out = d.process(blk([9, 10]))
    assert out[:, 0].tolist() == [9, 10]


def test_delay_zero_is_passthrough():
    d = DelayLine(channels=2)
    b = blk([1, 2, 3])
    assert d.process(b) is b


def test_gain_ramp_glides_then_holds():
    g = GainRamp(1.0)
    out = g.process(blk([1, 1, 1, 1, 1]), 0.0)
    assert out[0, 0] == 1.0 and out[-1, 0] == 0.0
    assert np.all(np.diff(out[:, 0]) <= 0)
    assert np.all(g.process(blk([1, 1]), 0.0) == 0.0)


def test_level_meter_attack_and_release():
    m = LevelMeter(channels=2, release=0.5, boost=1.0)
    assert np.allclose(m.update(blk([1, 1, 1])), 1.0)
    assert np.allclose(m.update(blk([0, 0, 0])), 0.5)


def test_test_tone_is_quiet_and_stereo():
    tone = make_test_tone(8000, 0.5)
    assert tone.shape == (4000, 2)
    assert np.abs(tone).max() < 0.5
