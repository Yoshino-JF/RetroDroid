from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[4] / "native/compat/unity4"
sys.path.insert(0, str(ROOT))
import stage


class UnityStageTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.src = self.work / "window-src"
        self.src.mkdir()
        self.profile = (1024, 512, "example.test", "example/test/Notifications")
        self.checks = "    pub(crate) fn probe_assemblies() { /* per-game */ }\n"
        mono = stage.read(ROOT / "mono.rs.in").replace("@ASSEMBLY_CHECKS@", self.checks)
        (self.src / "mono-probe.rs").write_bytes(mono.replace("\n", "\r\n").encode())
        unity = stage.read(ROOT / "unity-call.rs.in").replace("@WIDTH@", "1024").replace("@HEIGHT@", "512")
        (self.src / "unity-probe.rs").write_bytes((unity + "    pub(crate) fn probe_unity() {}\n").encode())

    def test_fresh_and_repeated(self):
        mono = self.src / "mono-probe.rs"
        before = mono.read_bytes()
        for _ in range(2):
            self.assertEqual(stage.stage(self.work, *self.profile), 20)
            self.assertEqual(mono.read_bytes(), before)
            text = stage.read(self.src / "hle/guest-reflection.rs")
            self.assertIn('"example.test"', text)
            self.assertIn('"example/test/Notifications"', text)

    def test_drift_no_partial_write(self):
        with self.assertRaisesRegex(ValueError, "unity-probe"):
            stage.stage(self.work, 1280, *self.profile[1:])
        self.assertFalse((self.src / "hle").exists())
        local = self.src / "motion-probe.rs"
        local.write_bytes(b"local edits")
        with self.assertRaisesRegex(ValueError, "motion-probe"):
            stage.stage(self.work, *self.profile)
        self.assertEqual(local.read_bytes(), b"local edits")
        self.assertFalse((self.src / "audio-probe.rs").exists())

    def test_invalid_profile(self):
        for profile in [(0, 512, "example.test", "x"), (640, 480, "bad/path", "x")]:
            with self.assertRaises(ValueError):
                stage.stage(self.work, *profile)


if __name__ == "__main__":
    unittest.main()
