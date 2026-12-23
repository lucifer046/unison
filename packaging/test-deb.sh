#!/bin/bash
# Install dist/*.deb in a clean container and check it plays to virtual outputs:
#   packaging/test-deb.sh debian:12 pipewire      packaging/test-deb.sh ubuntu:22.04 pulseaudio
set -euo pipefail
cd "$(dirname "$0")/.."
engine=$(command -v podman || command -v docker)
exec "$engine" run --rm --security-opt label=disable -v "$PWD/dist:/dist:ro" -e SERVER="$2" "docker.io/library/$1" bash -euc '
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
servers="pulseaudio"; [[ $SERVER == pipewire ]] && servers="pipewire pipewire-pulse wireplumber"
apt-get install -y -qq --no-install-recommends $servers pulseaudio-utils dbus /dist/unison-audio_*_amd64.deb > /tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; exit 1; }
useradd -m tester; install -d -m700 -o tester /run/user/1000
mkdir -p /run/dbus; dbus-daemon --system --fork
# no logind in a container, and WirePlumber 0.4 stops without it
conf=/home/tester/.config/wireplumber/bluetooth.lua.d; mkdir -p $conf
echo "bluez_monitor.properties[\"with-logind\"] = false" > $conf/51-no-logind.lua; chown -R tester /home/tester
cat > /tmp/run.sh <<"S"
export XDG_RUNTIME_DIR=/run/user/1000
if [[ $SERVER == pipewire ]]; then
    pipewire & sleep 1; wireplumber & pipewire-pulse & sleep 2
else
    pulseaudio --start --exit-idle-time=-1; sleep 1
fi 2> /dev/null
for s in one two; do pactl load-module module-null-sink sink_name=$s sink_properties=device.description=$s > /dev/null; done
pactl set-default-sink one; sleep 1
pactl info | grep "Server Name"
unison-audio --version
unison-audio --list
# idle virtual outputs run 2 s ahead; keep them at low latency for a fair measurement
for s in one two; do timeout 25 parec --latency-msec=10 -d $s.monitor > /dev/null & done; sleep 3
unison-audio --diag --tone --seconds 10 | tail -1
S
su tester -w SERVER -c "dbus-run-session bash /tmp/run.sh"
'
