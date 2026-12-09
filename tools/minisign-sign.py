#!/usr/bin/env python3
"""Signs a file the way `minisign -S` does (Ed25519, pre-hashed), with a
minisign secret key that has no password (made with `minisign -G -E -W`).
Used by the release build when minisign itself cannot read the key.

    python3 tools/minisign-sign.py KEYFILE FILE "trusted comment"

Writes FILE.minisig. Needs python3-cryptography.
"""
import base64
import hashlib
import sys

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


def main(key_path, path, comment):
    lines = [l for l in open(key_path, encoding="ascii").read().splitlines() if l.strip()]
    raw = base64.b64decode(lines[1] if lines[0].startswith("untrusted comment:") else lines[0])
    if len(raw) != 158 or raw[0:2] != b"Ed":
        sys.exit("not a classic Ed25519 minisign secret key")
    if raw[2:4] != b"\0\0":
        sys.exit("the key has a password; this signer only takes keys made with -W")
    key_id, sk, chk = raw[54:62], raw[62:126], raw[126:158]
    if hashlib.blake2b(b"Ed" + key_id + sk, digest_size=32).digest() != chk:
        sys.exit("the secret key is damaged (checksum)")
    priv = Ed25519PrivateKey.from_private_bytes(sk[:32])
    data = open(path, "rb").read()
    sig = priv.sign(hashlib.blake2b(data, digest_size=64).digest())
    glob = priv.sign(sig + comment.encode())
    with open(path + ".minisig", "w", encoding="ascii") as f:
        f.write("untrusted comment: signature from minisign secret key\n")
        f.write(base64.b64encode(b"ED" + key_id + sig).decode() + "\n")
        f.write("trusted comment: " + comment + "\n")
        f.write(base64.b64encode(glob).decode() + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
