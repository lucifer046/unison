#!/bin/bash
# One time only, by the repo owner: make the two keys that sign releases, store the secret
# halves as GitHub Actions secrets, and write the public halves to packaging/keys/.
# Back up the folder it prints. Without those keys, installed copies can never update again.
set -euo pipefail
cd "$(dirname "$0")/.."
safe="${1:-$HOME/unison-audio-release-keys}"
if [[ -e $safe ]]; then echo "$safe already exists; not replacing any keys" >&2; exit 1; fi
gh auth status > /dev/null
(umask 077; mkdir -p "$safe/gpg")

openssl genpkey -algorithm ed25519 -out "$safe/update.pem"
openssl pkey -in "$safe/update.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n' > packaging/keys/update.pub

export GNUPGHOME="$safe/gpg"
gpg --batch --quiet --passphrase '' --quick-generate-key "Unison Audio releases" ed25519 sign never
gpg --batch --armor --export-secret-keys > "$safe/apt.asc"
gpg --batch --export > packaging/keys/apt.gpg
gpgconf --kill gpg-agent || true
chmod 600 "$safe"/*.pem "$safe"/*.asc

gh secret set UPDATE_KEY < "$safe/update.pem"
gh secret set APT_KEY < "$safe/apt.asc"
echo "Done. Now:"
echo "  1. Back up $safe somewhere safe and private."
echo "  2. Commit packaging/keys/update.pub and packaging/keys/apt.gpg (these are public)."
