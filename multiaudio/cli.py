"""Command-line entry point.

multiaudio                      open the GUI (default)
multiaudio --list               list output devices with their index
multiaudio --test [1 3]         chime on the given devices (default: all)
multiaudio --cli                mirror to every non-default device in the terminal
multiaudio --cli --outputs 1,3 --delay 1=120 --volume 3=80
"""

from __future__ import annotations

import argparse
import logging
import sys
import time

from .devices import DeviceInfo


def _parse_map(items: list[str], what: str) -> dict[int, int]:
    out = {}
    for item in items or []:
        try:
            idx, val = item.split("=", 1)
            out[int(idx)] = int(val)
        except ValueError:
            raise SystemExit(f"Bad --{what} value {item!r}; expected INDEX=NUMBER") from None
    return out


def _print_devices(devices: list[DeviceInfo]) -> None:
    print()
    for i, d in enumerate(devices):
        mark = "*" if d.is_default else " "
        print(f" {mark} [{i}] {d.kind.label:<15} {d.name}")
    print("\n   * = system default (the source; it plays natively)\n")


def run_cli(args: argparse.Namespace) -> int:
    from .backend import default_backend
    from .engine import MultiOutputEngine, OutputSettings

    backend = default_backend()
    devices = backend.list_outputs()
    source = next((d for d in devices if d.is_default), None)
    if source is None:
        print("No default output device found.")
        return 1
    if args.outputs and args.outputs != "all":
        picked = [devices[int(i)] for i in args.outputs.split(",")]
    else:
        picked = [d for d in devices if not d.is_default]
    picked = [d for d in picked if d.id != source.id]
    if not picked:
        print("Nothing to mirror to: connect a second output device.")
        return 1

    delays = _parse_map(args.delay, "delay")
    volumes = _parse_map(args.volume, "volume")
    engine = MultiOutputEngine(backend)
    for d in picked:
        idx = devices.index(d)
        engine.add_output(
            d, OutputSettings(volume=volumes.get(idx, 100) / 100, delay_ms=delays.get(idx, 0))
        )
    engine.start(source.id)
    print(f"Source : {source.name}")
    for d in picked:
        print(f"Output : {d.name}")
    print("\nPlay anything. Ctrl+C to stop.\n")
    try:
        while True:
            left, right = engine.source_levels()
            bar = "#" * int(min(1.0, max(left, right)) * 30)
            states = " ".join(f"{s.state.value[:4]}" for s in engine.outputs().values())
            err = f"  capture error: {engine.capture_error}" if engine.capture_error else ""
            sys.stdout.write(f"\r[{bar:<30}] {states}{err}   ")
            sys.stdout.flush()
            time.sleep(0.1)
    except KeyboardInterrupt:
        print("\nStopping…")
    finally:
        engine.stop()
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="multiaudio",
        description="Play your computer's audio on several output devices at once.",
    )
    ap.add_argument("--list", action="store_true", help="list output devices and exit")
    ap.add_argument(
        "--test",
        nargs="*",
        type=int,
        metavar="INDEX",
        help="play a chime on these devices (default: all) and exit",
    )
    ap.add_argument("--cli", action="store_true", help="run in the terminal instead of the GUI")
    ap.add_argument("--outputs", help="comma-separated device indexes to mirror to, or 'all'")
    ap.add_argument("--delay", action="append", metavar="INDEX=MS", help="per-device delay")
    ap.add_argument("--volume", action="append", metavar="INDEX=PCT", help="per-device volume")
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args(argv)
    logging.basicConfig(level=logging.DEBUG if args.verbose else logging.WARNING)

    if args.list or args.test is not None:
        from .backend import default_backend
        from .engine import play_test_tone

        backend = default_backend()
        devices = backend.list_outputs()
        if args.list:
            _print_devices(devices)
            return 0
        targets = [devices[i] for i in args.test] if args.test else devices
        for dev_id, err in play_test_tone(backend, targets).items():
            name = next(d.name for d in targets if d.id == dev_id)
            print(f"{'OK  ' if err is None else 'FAIL'} {name}{'' if err is None else ': ' + err}")
        return 0

    if args.cli:
        return run_cli(args)

    from .gui.app import run_gui

    return run_gui()


if __name__ == "__main__":
    raise SystemExit(main())
