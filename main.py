"""
DualAudio Share - Main Entry Point
Supports Modern GUI Mode (--gui), Interactive Terminal CLI Mode (--cli),
and Device Listing (--list).
"""

import sys
import argparse
import time
from audio_engine import (
    get_all_output_devices,
    auto_pair_devices,
    AudioMirrorEngine,
    play_test_tone
)

def list_devices():
    print("\n=======================================================")
    print("           DETECTED AUDIO OUTPUT DEVICES               ")
    print("=======================================================\n")
    devices = get_all_output_devices()
    if not devices:
        print("  [!] No audio output devices found.")
        return

    for idx, d in enumerate(devices):
        prefix = " > " if d.is_default else "   "
        print(f"{prefix}[{idx}] {d.display_name}")

    print("\n" + "=" * 55)
    primary, companion = auto_pair_devices(devices)
    print("Auto-pairing recommendation:")
    print(f"  Primary (Default Source): {primary.name if primary else 'None'}")
    print(f"  Companion (Mirror Target): {companion.name if companion else 'None'}")
    print("=" * 55 + "\n")


def run_cli_mode(delay_ms=0, volume=1.0):
    print("\n=======================================================")
    print("     🎧 DualAudio Share - Interactive Console Mode     ")
    print("=======================================================\n")

    devices = get_all_output_devices()
    if not devices:
        print("[!] Error: No audio output devices found on this system.")
        return

    print("Available Output Devices:")
    for idx, d in enumerate(devices):
        def_tag = " (DEFAULT)" if d.is_default else ""
        print(f"  [{idx}] {d.badge} {d.name}{def_tag}")

    primary_dev, companion_dev = auto_pair_devices(devices)

    print("\n-------------------------------------------------------")
    print(f"Auto-selected Primary Device:   {primary_dev.name if primary_dev else 'N/A'}")
    print(f"Auto-selected Companion Device: {companion_dev.name if companion_dev else 'N/A'}")
    print("-------------------------------------------------------")

    print("\nPress ENTER to accept this pairing, or type 'c' to choose manually: ", end="")
    try:
        user_choice = input().strip().lower()
    except EOFError:
        user_choice = ""

    if user_choice == 'c':
        try:
            p_in = input(f"Enter Primary device index [default {devices.index(primary_dev)}]: ").strip()
            if p_in.isdigit() and int(p_in) < len(devices):
                primary_dev = devices[int(p_in)]

            c_in = input(f"Enter Companion device index [default {devices.index(companion_dev)}]: ").strip()
            if c_in.isdigit() and int(c_in) < len(devices):
                companion_dev = devices[int(c_in)]
        except Exception as e:
            print(f"Invalid input, using auto-paired devices. ({e})")

    if not primary_dev or not companion_dev:
        print("[!] Error: Both primary and companion devices must be selected.")
        return

    if primary_dev.id == companion_dev.id:
        print("[!] Error: Primary and Companion devices cannot be the same.")
        return

    print("\n[Optional] Play a test chime on both devices? (y/N): ", end="")
    try:
        test_choice = input().strip().lower()
    except EOFError:
        test_choice = "n"

    if test_choice == 'y':
        print("Playing test chime on both devices...")
        play_test_tone([primary_dev, companion_dev])
        print("Chime complete!")

    print(f"\n[Starting Audio Mirror]")
    print(f"  Source:    {primary_dev.name}")
    print(f"  Mirroring: {companion_dev.name}")
    print(f"  Delay:     {delay_ms} ms")
    print(f"  Volume:    {int(volume * 100)}%")
    print("\nNow you can play your movie in VLC, Chrome, Netflix, etc.")
    print("Audio will stream to BOTH devices simultaneously!")
    print("Press Ctrl+C to stop streaming.\n")

    engine = AudioMirrorEngine(
        primary_device=primary_dev,
        companion_device=companion_dev,
        samplerate=48000,
        blocksize=1024
    )
    engine.set_volume(volume)
    engine.set_delay_ms(delay_ms)
    engine.start()

    try:
        while True:
            left_rms, right_rms = engine.get_meter_levels()
            left_bars = "#" * int(min(1.0, left_rms) * 20)
            right_bars = "#" * int(min(1.0, right_rms) * 20)
            sys.stdout.write(f"\rStreaming... VU Meter: L: [{left_bars:<20}] R: [{right_bars:<20}] ")
            sys.stdout.flush()
            time.sleep(0.1)
    except KeyboardInterrupt:
        print("\n\nStopping audio mirror...")
    finally:
        engine.stop()
        print("Audio mirror stopped cleanly. Goodbye!\n")


def main():
    parser = argparse.ArgumentParser(
        description="DualAudio Share: Stream media audio to Bluetooth earbuds and wired earphones simultaneously."
    )
    parser.add_argument("--cli", action="store_true", help="Launch in interactive Command Line Interface (CLI) mode.")
    parser.add_argument("--list", action="store_true", help="List all detected audio devices and exit.")
    parser.add_argument("--test", action="store_true", help="Play test tone on all detected devices and exit.")
    parser.add_argument("--delay", type=int, default=0, help="Delay in milliseconds for companion device (e.g. 120).")
    parser.add_argument("--vol", type=float, default=1.0, help="Volume scale for companion device (e.g. 1.0 = 100%%).")

    args = parser.parse_args()

    if args.list:
        list_devices()
        return

    if args.test:
        print("Playing test chime on all audio devices...")
        devs = get_all_output_devices()
        play_test_tone(devs)
        print("Test complete.")
        return

    if args.cli:
        run_cli_mode(delay_ms=args.delay, volume=args.vol)
        return

    # Default: Try to launch GUI, fall back to CLI if GUI cannot initialize
    try:
        from gui import run_gui
        run_gui()
    except Exception as e:
        print(f"[!] Notice: Graphical interface could not start ({e}).")
        print("[*] Falling back to CLI mode...")
        run_cli_mode(delay_ms=args.delay, volume=args.vol)


if __name__ == "__main__":
    main()
