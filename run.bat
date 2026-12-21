@echo off
title Multi Audio
cd /d "%~dp0"

if not exist ".venv\Scripts\python.exe" (
    echo First run: creating virtual environment...
    python -m venv .venv || (echo [ERROR] Python 3.10+ is required: https://www.python.org/ & pause & exit /b 1)
    ".venv\Scripts\python.exe" -m pip install -q -r requirements.txt || (pause & exit /b 1)
)

start "" ".venv\Scripts\pythonw.exe" -m multiaudio
