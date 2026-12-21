#!/usr/bin/env sh
# Linux / macOS launcher: creates .venv on first run, then opens the GUI.
set -e
cd "$(dirname "$0")"
if [ ! -x .venv/bin/python ]; then
    echo "First run: creating virtual environment..."
    python3 -m venv .venv
    .venv/bin/python -m pip install -q -r requirements.txt
fi
exec .venv/bin/python -m multiaudio "$@"
