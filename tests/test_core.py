import tempfile
import unittest
from pathlib import Path

import core


class CoreTests(unittest.TestCase):
    def test_vsr_command(self):
        args = core.command("C:/Tools/NVEncC64.exe", "C:/Video files/in.mp4",
                            "C:/Video files/out.mkv", core.Options())
        self.assertIn("algo=ngx-vsr,vsr-quality=4,vsr-strength=1", args)
        self.assertIn("--audio-copy", args)
        self.assertIn("main10", args)
        self.assertIn('"C:/Video files/in.mp4"', core.display_command(args))

    def test_preview_fallback(self):
        opt = core.Options(algorithm="lanczos", codec="av1", preview=True, start=10, length=20)
        args = core.command("enc", "in", "out.mkv", opt)
        self.assertIn("algo=lanczos", args)
        self.assertEqual(args[args.index("--seekto") + 1], "30")
        self.assertNotIn("main10", args)

    def test_target(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "out.mkv"
            core.validate_target(str(p))
            self.assertNotEqual(core.partial_path(str(p)), core.partial_path(str(p)))
            p.touch()
            with self.assertRaises(ValueError):
                core.validate_target(str(p))

    def test_invalid_dimensions(self):
        with self.assertRaises(ValueError):
            core.command("enc", "in", "out", core.Options(width=123))

    def test_progress(self):
        self.assertEqual(core.parse_progress("[ 12.5%] 60 fps ETA 00:12 3000 kbps 20 MB"),
                         (12.5, "60 fps", "ETA 00:12", "3000 kb/s", "20 MB"))
