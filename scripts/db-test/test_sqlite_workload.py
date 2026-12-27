"""检查生成路径保护、固定摘要和数据变更检测。"""

from contextlib import redirect_stdout
import io
from pathlib import Path
import sqlite3
import tempfile
import unittest

import sqlite_workload as workload


class SqliteWorkloadTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory(prefix="operlith-workload-test-")
        cls.path = Path(cls.directory.name).resolve() / "10k.sqlite3"
        _, cls.digest = workload.generate(cls.path, 10_000)

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def test_fixed_digest_and_native_checks(self):
        self.assertEqual(self.digest, "b87d35f2fcc4c7d794a6f9bf275109e09956c18f5c22aaf6236d41c66465efa3")
        with redirect_stdout(io.StringIO()):
            workload.verify(self.path)

    def test_rejects_existing_and_relative_paths(self):
        with self.assertRaises(FileExistsError):
            workload.generate(self.path, 10_000)
        with self.assertRaises(ValueError):
            workload.generate(Path("relative.sqlite3"), 10_000)
        link = self.path.with_name("link.sqlite3")
        link.symlink_to(self.path)
        try:
            with self.assertRaises(FileExistsError):
                workload.generate(link, 10_000)
        finally:
            link.unlink()

    def test_detects_changed_record(self):
        connection = sqlite3.connect(self.path)
        try:
            original = connection.execute("SELECT label FROM workload WHERE id = 1").fetchone()[0]
            connection.execute("UPDATE workload SET label = 'changed' WHERE id = 1")
            connection.commit()
            try:
                with self.assertRaisesRegex(ValueError, "摘要不匹配"):
                    workload.verify(self.path)
            finally:
                connection.execute("UPDATE workload SET label = ? WHERE id = 1", (original,))
                connection.commit()
        finally:
            connection.close()


if __name__ == "__main__":
    unittest.main()
