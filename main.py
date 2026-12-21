"""Kept so `python main.py` still works. The real entry point is `multiaudio.cli:main`."""

from multiaudio.cli import main

if __name__ == "__main__":
    raise SystemExit(main())
