"""Real-hardware health check: is every output keeping up with the source?

Runs the real engine (source = system default, outputs = every other device)
and reports per output: frames played per second (must be ~= samplerate),
frames dropped (latency cap hit) and underruns (device buffer ran dry).
Those three numbers are what you hear: low rate / drops / underruns = crackle
or a buzzing, chopped mirror.

    python -m multiaudio.diagnostics            # 5 s check
    python -m multiaudio.diagnostics --seconds 15

(Recording an output's loopback is not used for this: drivers such as Realtek
apply speaker effects before loopback, so the recording never matches the source.)
"""

from __future__ import annotations

import argparse
import time
from dataclasses import dataclass

from .backend import AudioBackend, default_backend
from .engine import MultiOutputEngine, OutputSettings, SinkState


@dataclass
class OutputHealth:
    name: str
    rate: float
    dropped: int
    underruns: int
    state: SinkState
    error: str | None
    samplerate: int

    @property
    def ok(self) -> bool:
        return (
            self.state is SinkState.PLAYING
            and abs(self.rate - self.samplerate) < self.samplerate * 0.03
            and self.dropped <= self.samplerate * 0.01
            and self.underruns <= 2
        )

    def __str__(self) -> str:
        verdict = "OK  " if self.ok else "BAD "
        extra = f"  error: {self.error}" if self.error else ""
        return (
            f"{verdict} {self.name}: {self.rate:,.0f}/{self.samplerate:,} frames/s, "
            f"dropped {self.dropped}, underruns {self.underruns}{extra}"
        )


def run_check(
    backend: AudioBackend | None = None, seconds: float = 5.0, samplerate: int = 48000
) -> tuple[str, list[OutputHealth]]:
    backend = backend or default_backend()
    devices = backend.list_outputs()
    source = next(d for d in devices if d.is_default)
    outputs = [d for d in devices if not d.is_default]
    if not outputs:
        raise SystemExit("Need a second output device: plug in earphones or pair buds.")
    engine = MultiOutputEngine(backend, samplerate=samplerate)
    for d in outputs:
        engine.add_output(d, OutputSettings())
    engine.start(source.id)
    try:
        time.sleep(1.0)  # settle
        sinks = engine.outputs()
        before = {k: (s.frames_played, s.frames_dropped, s.underruns) for k, s in sinks.items()}
        time.sleep(seconds)
        report = []
        for k, s in sinks.items():
            p0, d0, u0 = before[k]
            report.append(
                OutputHealth(
                    s.device.name,
                    (s.frames_played - p0) / seconds,
                    s.frames_dropped - d0,
                    s.underruns - u0,
                    s.state,
                    s.error,
                    samplerate,
                )
            )
        capture = engine.capture_error or "OK"
    finally:
        engine.stop()
    return f"Source {source.name}: capture {capture}", report


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    ap.add_argument("--seconds", type=float, default=5.0)
    args = ap.parse_args()
    print(f"Mirroring for {args.seconds:g} s and measuring every output...\n")
    header, report = run_check(seconds=args.seconds)
    print(header)
    for r in report:
        print(r)
    raise SystemExit(0 if all(r.ok for r in report) else 1)


if __name__ == "__main__":
    main()
