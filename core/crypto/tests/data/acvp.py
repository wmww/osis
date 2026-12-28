#!/usr/bin/env python3
"""acvp.py DIR [--all]: core/crypto/tests/data/acvp.txt from NIST's ACVP vectors, on stdout. DIR holds, each as
<name>.json, gen-val/json-files/<name>/internalProjection.json of github.com/usnistgov/ACVP-Server for the
names below. One case a line: its kind, then its fields in hex (`-` empty). The committed file has, of each
kind and reason of refusal, the shortest case; --all gives every case, for OSIS_ACVP_FILE."""
import json, sys

RAW = {"seed", "pk", "sk", "context", "message", "rnd", "signature", "d", "z", "ek", "dk", "m", "c", "k"}


def groups(name, **want):
    with open(f"{sys.argv[1]}/{name}.json") as f:
        for g in json.load(f)["testGroups"]:
            if all(g.get(k) == v for k, v in want.items()):
                yield from g["tests"]


def emit(kind, tests, fields):
    least = {}
    lines = []
    for t in tests:
        line = " ".join([kind] + [(t[f].lower() or "-") if f in RAW else f"{int(t[f]):02x}" for f in fields])
        lines.append(line)
        why = t.get("reason")
        if why not in least or len(line) < len(least[why]):
            least[why] = line
    print("\n".join(lines if "--all" in sys.argv else least.values()))


dsa, kem = {"parameterSet": "ML-DSA-65"}, {"parameterSet": "ML-KEM-768"}
pure = {"signatureInterface": "external", "preHash": "pure"}
emit("dsa-keygen", groups("ML-DSA-keyGen-FIPS204", **dsa), ["seed", "pk", "sk"])
emit("dsa-sign", groups("ML-DSA-sigGen-FIPS204", deterministic=False, **pure, **dsa), ["sk", "pk", "context", "message", "rnd", "signature"])
emit("dsa-verify", groups("ML-DSA-sigVer-FIPS204", **pure, **dsa), ["pk", "context", "message", "signature", "testPassed"])
emit("kem-keygen", groups("ML-KEM-keyGen-FIPS203", **kem), ["d", "z", "ek", "dk"])
emit("kem-encap", groups("ML-KEM-encapDecap-FIPS203", function="encapsulation", **kem), ["ek", "m", "c", "k"])
emit("kem-decap", groups("ML-KEM-encapDecap-FIPS203", function="decapsulation", **kem), ["dk", "ek", "c", "k"])
emit("kem-key", groups("ML-KEM-encapDecap-FIPS203", function="encapsulationKeyCheck", **kem), ["ek", "testPassed"])
