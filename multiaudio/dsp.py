"""Small, vectorised audio helpers used on the real-time path.

Rules for this module (see CLAUDE.md): numpy only, no per-sample Python loops,
every function works on float32 ``(frames, channels)`` blocks.
"""

from __future__ import annotations

import numpy as np

Block = np.ndarray  # float32, shape (frames, channels)


def ensure_channels(block: Block, channels: int) -> Block:
    """Return ``block`` as (frames, channels): mono is duplicated, extra channels dropped."""
    if block.ndim == 1:
        block = block[:, None]
    have = block.shape[1]
    if have == channels:
        return block
    if have == 1:
        return np.repeat(block, channels, axis=1)
    if channels == 1:
        return block.mean(axis=1, keepdims=True)
    if have > channels:
        return block[:, :channels]
    pad = np.repeat(block[:, -1:], channels - have, axis=1)
    return np.concatenate([block, pad], axis=1)


def ms_to_frames(ms: float, samplerate: int) -> int:
    return max(0, int(round(ms * samplerate / 1000.0)))


class DelayLine:
    """FIFO delay. ``process`` returns a block of the same length, delayed.

    Changing the delay takes effect on the next block: growing it inserts
    silence, shrinking it skips audio. Either way there is no reallocation of
    the whole buffer and no reset to silence (unlike the old implementation).
    """

    def __init__(self, channels: int, delay_frames: int = 0) -> None:
        self.channels = channels
        self._buf = np.zeros((delay_frames, channels), dtype=np.float32)
        self._target = delay_frames

    @property
    def delay_frames(self) -> int:
        return self._target

    def set_delay_frames(self, frames: int) -> None:
        self._target = max(0, int(frames))

    def process(self, block: Block) -> Block:
        n = len(block)
        if self._target == 0 and len(self._buf) == 0:
            return block
        diff = self._target - len(self._buf)
        if diff > 0:
            self._buf = np.concatenate([np.zeros((diff, self.channels), np.float32), self._buf])
        elif diff < 0:
            self._buf = self._buf[-diff:]
        joined = np.concatenate([self._buf, block.astype(np.float32, copy=False)])
        out, self._buf = joined[:n], joined[n:]
        return out


class GainRamp:
    """Applies a gain that glides linearly across one block when changed (no zipper noise)."""

    def __init__(self, gain: float = 1.0) -> None:
        self._current = float(gain)

    def process(self, block: Block, target: float) -> Block:
        target = float(target)
        if target == self._current:
            return block if target == 1.0 else block * np.float32(target)
        ramp = np.linspace(self._current, target, len(block), dtype=np.float32)[:, None]
        self._current = target
        return block * ramp


def rms(block: Block) -> np.ndarray:
    """Per-channel RMS of a block (0.0 for an empty block)."""
    if len(block) == 0:
        return np.zeros(block.shape[1] if block.ndim == 2 else 1, dtype=np.float32)
    return np.sqrt(np.mean(np.square(block, dtype=np.float32), axis=0))


class LevelMeter:
    """Fast-attack / slow-release level for UI meters. Values are roughly 0..1."""

    def __init__(self, channels: int = 2, release: float = 0.82, boost: float = 2.5) -> None:
        self.levels = np.zeros(channels, dtype=np.float32)
        self.release = release
        self.boost = boost

    def update(self, block: Block) -> np.ndarray:
        cur = rms(ensure_channels(block, len(self.levels))) * self.boost
        self.levels = np.maximum(cur, self.levels * self.release)
        return self.levels

    def reset(self) -> None:
        self.levels[:] = 0.0


def make_test_tone(samplerate: int = 48000, duration: float = 0.6, channels: int = 2) -> Block:
    """A soft two-note chime (E5 then A5) with bell-like decay."""
    t = np.arange(int(samplerate * duration), dtype=np.float32) / samplerate
    half = duration / 2
    wave = np.zeros_like(t)
    for start, freq in ((0.0, 659.25), (half * 0.6, 880.0)):
        local = np.clip(t - start, 0, None)
        env = np.where(t >= start, np.exp(-6 * local / duration), 0.0)
        attack = np.clip(local / 0.005, 0, 1)
        wave += 0.18 * env * attack * np.sin(2 * np.pi * freq * local)
    return ensure_channels(wave.astype(np.float32), channels)
