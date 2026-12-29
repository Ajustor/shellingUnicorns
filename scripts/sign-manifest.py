#!/usr/bin/env python3
"""Sign `latest.json` for the in-app updater (Ed25519).

Usage: sign-manifest.py <latest.json> <public-key-file>

The private key is read from the UPDATE_SIGNING_KEY environment variable (a
PEM Ed25519 private key, a GitHub secret). The script adds a `signature`
field (hex) to the manifest, signing the canonical payload that
crates/infrastructure/src/update/manifest.rs rebuilds: keep both in sync.

Before anything is written it checks <public-key-file> (hex, the key built
into the app): the placeholder (`CLE-PUBLIQUE-A-FOURNIR`, see
docs/superpowers/plans/2026-12-24-jalon-5-publication.md, task 13) is
refused, and so is a secret whose public half is not that key. After
signing, the signature is verified with <public-key-file> itself (not with
the key derived from the secret): a wrong secret, or a wrong file, fails the
release instead of publishing a manifest every client refuses. The release
workflow runs it on a probe manifest in its first job, dry run included.

Signing uses `openssl pkeyutl -rawin` (OpenSSL 3, on the GitHub runners): no
Python package to install.

Make a key pair (once, outside the repository; task 13 of the plan):
    openssl genpkey -algorithm ed25519 -out shellingUnicorns-update-signing-key.pem
    openssl pkey -in shellingUnicorns-update-signing-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32
The PEM goes into the UPDATE_SIGNING_KEY secret, the hex into
crates/infrastructure/update-signing-key.pub.
"""
import json
import re
import os
import subprocess
import sys
import tempfile

HEADER = b"update-manifest-v1\n"
# The DER prefix of an Ed25519 SubjectPublicKeyInfo: these 12 bytes, then
# the 32 bytes of the key.
SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")


def field(value):
    data = value.encode("utf-8")
    return str(len(data)).encode() + b":" + data + b"\n"


def payload(manifest):
    assets = manifest.get("assets", [])
    out = HEADER
    out += field(manifest["version"])
    out += field(manifest["page_url"])
    out += field(manifest.get("notes", ""))
    out += field(str(len(assets)))
    for a in assets:
        out += field(a["name"]) + field(a["url"]) + field(a["sha256"])
    return out


def openssl(*args, data=None):
    return subprocess.run(["openssl", *args], input=data, capture_output=True, check=True).stdout


def main():
    manifest_path, public_key_path = sys.argv[1:3]
    key_pem = os.environ.get("UPDATE_SIGNING_KEY", "").strip()
    if not key_pem:
        sys.exit("::error::UPDATE_SIGNING_KEY is not set: the updater refuses an unsigned latest.json")
    with open(public_key_path, encoding="utf-8") as f:
        expected = f.read().strip().lower()
    if not re.fullmatch(r"[0-9a-f]{64}", expected):
        sys.exit(
            f"::error::{public_key_path} n'a pas la clé publique de release (bouche-trou) : "
            "voir le plan du jalon 5, tâche 13"
        )
    with open(manifest_path, encoding="utf-8") as f:
        manifest = json.load(f)
    manifest.pop("signature", None)

    with tempfile.TemporaryDirectory() as tmp:
        key = os.path.join(tmp, "key.pem")
        fd = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(key_pem + "\n")
        public = openssl("pkey", "-in", key, "-pubout", "-outform", "DER")[-32:].hex()
        if public != expected:
            sys.exit(
                f"::error::UPDATE_SIGNING_KEY's public key {public} is not the one in "
                f"{public_key_path} ({expected})"
            )
        data = os.path.join(tmp, "payload")
        with open(data, "wb") as f:
            f.write(payload(manifest))
        signature = openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", data)
        # Verified with the committed key, as the app will.
        pub = os.path.join(tmp, "public.der")
        with open(pub, "wb") as f:
            f.write(SPKI_PREFIX + bytes.fromhex(expected))
        sig = os.path.join(tmp, "signature")
        with open(sig, "wb") as f:
            f.write(signature)
        check = subprocess.run(
            ["openssl", "pkeyutl", "-verify", "-pubin", "-keyform", "DER", "-inkey", pub,
             "-rawin", "-in", data, "-sigfile", sig],
            capture_output=True,
        )
        if check.returncode != 0:
            sys.exit(f"::error::the signature does not verify with {public_key_path}")

    if len(signature) != 64:
        sys.exit(f"::error::unexpected Ed25519 signature length {len(signature)}")
    manifest["signature"] = signature.hex()
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
