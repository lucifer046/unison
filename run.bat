@echo off
title DualAudio Share - Movie Audio Splitter
cd /d "%~dp0"

echo =======================================================
echo          DualAudio Share - Movie Audio Splitter        
echo =======================================================
echo.

python --version >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Python is not installed or not in your PATH.
    echo Please install Python from https://www.python.org/
    pause
    exit /b
)

python main.py
if errorlevel 1 (
    echo.
    echo [Notice] If there was an issue, try running: pip install -r requirements.txt
    pause
)
