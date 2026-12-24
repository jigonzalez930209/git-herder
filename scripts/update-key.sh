#!/usr/bin/env bash
# Makes the key that signs the update manifest. Run once, by whoever owns the project:
#   scripts/update-key.sh <folder outside the repository>
# It leaves the private key in that folder (keep a copy somewhere safe: without it no
# installed Git Herder will accept another update) and the public one in packaging/.
set -euo pipefail
out="${1:?folder for the private key}"
root="$(cd "$(dirname "$0")/.." && pwd)"
key="$out/git-herder-update-key.pem"
[[ -e "$key" ]] && { echo "$key already exists" >&2; exit 1; }
umask 077
mkdir -p "$out"
openssl genpkey -algorithm ed25519 -out "$key"
openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > "$root/packaging/update-key.pub"
echo "Public key written to packaging/update-key.pub: commit it."
echo "Give the private one to the release workflow with:"
echo "  gh secret set GIT_HERDER_UPDATE_KEY < '$key'"
