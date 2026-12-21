import hashlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import py7zr
import downloader


class DownloadTests(unittest.TestCase):
    def test_install_verified_archive(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            exe = root / "NVEncC64.exe"
            exe.write_bytes(b"test executable")
            archive = root / "test.7z"
            with py7zr.SevenZipFile(archive, "w") as z:
                z.write(exe, "NVEncC64.exe")
            data = archive.read_bytes()
            asset = dict(url="https://example.invalid", tag="test", size=len(data),
                         digest=hashlib.sha256(data).hexdigest())
            with patch.object(downloader, "tools_root", return_value=root / "tools"), \
                 patch.object(downloader.urllib.request, "urlopen", return_value=io.BytesIO(data)):
                installed = Path(downloader.install(asset))
            self.assertEqual(installed.read_bytes(), b"test executable")

    def test_bad_checksum_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            asset = dict(url="https://example.invalid", tag="test", size=3, digest="0" * 64)
            with patch.object(downloader, "tools_root", return_value=Path(temp)), \
                 patch.object(downloader.urllib.request, "urlopen", return_value=io.BytesIO(b"bad")):
                with self.assertRaisesRegex(RuntimeError, "checksum"):
                    downloader.install(asset)
