import hashlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import downloader


class DownloadTests(unittest.TestCase):
    def test_install_bcj2_archive(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            exe = root / "NVEncC64.exe"
            exe.write_bytes(downloader.extractor().read_bytes())
            archive = root / "test.7z"
            subprocess.run([str(downloader.extractor()), "a", str(archive), str(exe),
                            "-m0=BCJ2", "-m1=LZMA2", "-m2=LZMA2", "-m3=LZMA2",
                            "-mb0:1", "-mb0s1:2", "-mb0s2:3"],
                           check=True, capture_output=True)
            data = archive.read_bytes()
            asset = dict(url="https://example.invalid", tag="test", size=len(data),
                         digest=hashlib.sha256(data).hexdigest())
            with patch.object(downloader, "tools_root", return_value=root / "tools"), \
                 patch.object(downloader.urllib.request, "urlopen", return_value=io.BytesIO(data)):
                installed = Path(downloader.install(asset))
            self.assertEqual(installed.read_bytes(), exe.read_bytes())

    def test_bad_checksum_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            asset = dict(url="https://example.invalid", tag="test", size=3, digest="0" * 64)
            with patch.object(downloader, "tools_root", return_value=Path(temp)), \
                 patch.object(downloader.urllib.request, "urlopen", return_value=io.BytesIO(b"bad")):
                with self.assertRaisesRegex(RuntimeError, "checksum"):
                    downloader.install(asset)
