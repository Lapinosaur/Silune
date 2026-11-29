"""Prepare stable release assets from the same Cargo package used for the build."""
import argparse
import hashlib
import re
import subprocess
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_BYTES = 10_000_000


def stable_tag(version):
    if not re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", version):
        raise ValueError("A stable Cargo package version is required")
    return "v" + version


def prepare_assets(directory):
    executable = directory / "Silune.exe"
    size = executable.stat().st_size
    if not 0 < size <= MAX_BYTES:
        raise ValueError(f"Invalid release size: {size} bytes")
    digest = hashlib.sha256(executable.read_bytes()).hexdigest()
    (directory / "SHA256SUMS.txt").write_bytes(f"{digest}  Silune.exe\n".encode("ascii"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--tag", action="store_true")
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--no-deps"], cwd=ROOT
    ))
    package = next(item for item in metadata["packages"] if Path(item["manifest_path"]) == ROOT / "Cargo.toml")
    tag = stable_tag(package["version"])
    if not (ROOT / "docs" / "releases" / f"{tag}.md").read_text(encoding="utf-8").strip():
        raise ValueError("Empty release notes")
    if args.tag:
        print(tag)
    else:
        prepare_assets(ROOT / "dist")


if __name__ == "__main__":
    main()
