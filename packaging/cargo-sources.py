#!/usr/bin/env python3
"""Generate Flatpak sources for a Cargo.lock containing only crates.io deps."""
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def generate(lock):
    sources = [{
        "type": "inline", "dest": "cargo", "dest-filename": "config.toml",
        "contents": '[source.crates-io]\nreplace-with = "vendored-sources"\n'
                    '[source.vendored-sources]\ndirectory = "cargo/vendor"\n',
    }]
    for package in lock["package"]:
        if "source" not in package:
            continue
        name, version = package["name"], package["version"]
        checksum = package.get("checksum", "")
        if (package["source"] != REGISTRY or not re.fullmatch(r"[a-f0-9]{64}", checksum)
                or not re.fullmatch(r"[a-zA-Z0-9_.+-]+", f"{name}-{version}")):
            raise ValueError(f"Unsupported Cargo dependency: {name} {version}")
        directory = f"cargo/vendor/{name}-{version}"
        sources.extend([
            {
                "type": "archive", "archive-type": "tar-gzip", "strip-components": 1,
                "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "sha256": checksum, "dest": directory,
            },
            {
                "type": "inline", "dest": directory, "dest-filename": ".cargo-checksum.json",
                "contents": json.dumps({"package": checksum, "files": {}}),
            },
        ])
    return sources


if __name__ == "__main__":
    with (ROOT / "Cargo.lock").open("rb") as file:
        sources = generate(tomllib.load(file))
    (ROOT / "cargo-sources.json").write_text(json.dumps(sources, indent=2) + "\n", encoding="utf-8")
