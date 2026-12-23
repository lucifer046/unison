#!/bin/bash
# Turn dist/ into a signed release: update.json for the self-updating downloads, and the
# index files that make the release page work as an apt repository.
# Needs UPDATE_KEY (Ed25519, PEM) and APT_KEY (armored GPG private key) in the environment.
set -euo pipefail
cd "$(dirname "$0")/../dist"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
keys=$(mktemp -d); trap 'rm -rf "$keys"' EXIT; chmod 700 "$keys"

python3 - "$version" unison-audio-x86_64.AppImage unison-audio-linux-x86_64.tar.gz > update.json <<'P'
import hashlib, json, sys
files = {f: hashlib.sha256(open(f, "rb").read()).hexdigest() for f in sys.argv[2:]}
print(json.dumps({"version": sys.argv[1], "files": files}, indent=1))
P
(umask 077; printf '%s\n' "$UPDATE_KEY" > "$keys/update.pem")
openssl pkeyutl -sign -rawin -inkey "$keys/update.pem" -in update.json -out update.json.sig
# the key must match the one compiled into the program, or nobody could update again
[[ $(openssl pkey -in "$keys/update.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n') == "$(tr -d '[:space:]' < ../packaging/keys/update.pub)" ]] \
    || { echo "UPDATE_KEY does not match packaging/keys/update.pub" >&2; exit 1; }

apt-ftparchive packages . | sed 's#^Filename: \./#Filename: #' > Packages
apt-ftparchive -o APT::FTPArchive::Release::Origin="Unison Audio" \
    -o APT::FTPArchive::Release::Suite=stable release . > "$keys/Release"
export GNUPGHOME="$keys/gpg"; mkdir -m700 "$GNUPGHOME"
printf '%s\n' "$APT_KEY" | gpg --batch --quiet --import
gpg --batch --yes --clearsign -o InRelease "$keys/Release"
gpgv --keyring ../packaging/keys/apt.gpg InRelease   # same check for the apt key
ls -l
