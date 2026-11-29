import hashlib
import tempfile
import unittest
from pathlib import Path

from release_assets import MAX_BYTES, prepare_assets, stable_tag


class ReleaseAssetTests(unittest.TestCase):
    def test_tag_requires_stable_semver(self):
        self.assertEqual(stable_tag("0.1.0"), "v0.1.0")
        for value in ("0.1", "1.02.3", "1.0.0-rc.1", "v1.2.3", "1.0.0+build"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                stable_tag(value)

    def test_checksum_exact_bytes_and_budget_boundary(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            executable = directory / "Silune.exe"
            with executable.open("wb") as stream:
                stream.truncate(MAX_BYTES)
            prepare_assets(directory)
            digest = hashlib.sha256(executable.read_bytes()).hexdigest()
            self.assertEqual((directory / "SHA256SUMS.txt").read_bytes(), f"{digest}  Silune.exe\n".encode())
            for size in (MAX_BYTES + 1, 0):
                with executable.open("wb") as stream:
                    stream.truncate(size)
                with self.subTest(size=size), self.assertRaises(ValueError):
                    prepare_assets(directory)
