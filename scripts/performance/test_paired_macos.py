"""交替测量工具的输入与阈值回归。运行 python3 -m unittest discover -s scripts/performance。"""

import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch


sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("paired", Path(__file__).with_name("paired-macos.py"))
paired = importlib.util.module_from_spec(spec)
spec.loader.exec_module(paired)


class PairedTests(unittest.TestCase):
    def test_threshold_uses_range_and_requires_four_high_samples(self):
        def samples(values):
            return [{"wall_seconds": value} for value in values]

        base = samples([10, 10, 10, 10, 12])
        result = paired.compare_summary(base, samples([13, 13, 13, 13, 10]), "wall_seconds")
        self.assertEqual(result["threshold"], 2)
        self.assertTrue(result["requires_recheck"])
        self.assertFalse(paired.compare_summary(
            base, samples([13, 13, 13, 10, 10]), "wall_seconds"
        )["requires_recheck"])

    def test_sqlite_metrics_remain_separate(self):
        base = [{"sqlite_first_page_ns": {"10000": 800000, "100000": 900000}}] * 5
        current = [{"sqlite_first_page_ns": {"10000": 1200000, "100000": 900000}}] * 5
        self.assertTrue(paired.compare_summary(base, current, "sqlite_10000", 1e6)["requires_recheck"])
        self.assertFalse(paired.compare_summary(base, current, "sqlite_100000", 1e6)["requires_recheck"])

    def test_rejects_incomplete_or_wrong_artifact(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            source, target = root / "source", root / "target"
            source.mkdir()
            (target / "release").mkdir(parents=True)
            binary = target / "release" / "test"
            binary.write_text("test")
            artifact = {"reason": "compiler-artifact", "executable": str(binary),
                        "manifest_path": str(source / "Cargo.toml"),
                        "target": {"name": "test", "src_path": str(source / "test.rs")},
                        "profile": {"test": True}}
            path = root / "build.jsonl"

            def write(items):
                path.write_text("\n".join(json.dumps(item) for item in items))

            write([artifact])
            with self.assertRaises(ValueError):
                paired.read_artifacts(path, source, target)
            done = {"reason": "build-finished", "success": True}
            write([artifact, done])
            self.assertEqual(paired.read_artifacts(path, source, target)["test"][0], binary)
            artifact["manifest_path"] = str(root / "other" / "Cargo.toml")
            write([artifact, done])
            with self.assertRaises(ValueError):
                paired.read_artifacts(path, source, target)
            artifact["manifest_path"] = str(source / "Cargo.toml")
            with self.assertRaises(ValueError):
                paired.read_artifacts(path, source, root / "other-target")

    def test_same_binary_is_rejected_before_sampling(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binary = root / "test"
            binary.write_text("test")
            cases = (("case", "test", "suffix", False),)

            def version(_, name, target):
                return name, {"test": (binary, root)}

            with patch.object(paired, "load_version", side_effect=version), \
                 patch.object(paired.baseline, "CASES", cases), \
                 patch.object(paired.baseline, "find_test", return_value="suffix"), \
                 patch.object(paired, "test_source", return_value=("file", "hash", "hash")):
                with self.assertRaisesRegex(ValueError, "同一二进制"):
                    paired.run_pair(root, {"base": root, "current": root})

    def test_sample_failure_propagates(self):
        process = MagicMock()
        process.returncode = 1
        process.communicate.return_value = ("test result: FAILED", "")
        with patch.object(paired.baseline.subprocess, "Popen", return_value=process):
            with self.assertRaisesRegex(RuntimeError, "test failed or did not run once"):
                paired.baseline.sample(Path("/test"), "sample_test", False, {})


if __name__ == "__main__":
    unittest.main()
