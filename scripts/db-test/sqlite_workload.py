#!/usr/bin/env python3
"""生成和核验本地合成 SQLite 固定负载。"""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import sys
import threading
import time


SIZES = (10_000, 100_000)
VERSION = "1"
COLUMNS = (
    "id", "group_id", "external_id", "label", "status", "category", "owner",
    "region", "created_at", "updated_at", "priority", "quantity", "amount_cents",
    "enabled", "revision", "source", "tag", "short_text", "long_text", "extra_json",
    "note", "archived_at",
)
SCHEMA = """
CREATE TABLE workload (
    id INTEGER PRIMARY KEY,
    group_id INTEGER NOT NULL,
    external_id TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    status TEXT NOT NULL,
    category TEXT NOT NULL,
    owner TEXT NOT NULL,
    region TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT,
    priority INTEGER NOT NULL,
    quantity INTEGER NOT NULL,
    amount_cents INTEGER NOT NULL,
    enabled INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    source TEXT NOT NULL,
    tag TEXT NOT NULL,
    short_text TEXT NOT NULL,
    long_text TEXT NOT NULL,
    extra_json TEXT NOT NULL,
    note TEXT,
    archived_at TEXT
);
CREATE INDEX idx_workload_group_id ON workload(group_id, id);
CREATE INDEX idx_workload_status_id ON workload(status, id);
CREATE TABLE workload_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"""
PAGE_SQL = "SELECT * FROM workload ORDER BY id"
LONG_SQL = "SELECT id, external_id, label, long_text FROM workload ORDER BY id"
# 两侧各限定前 10,000 行。索引覆盖计算字段，避免反复读取长文本。
SLOW_SQL = """SELECT SUM((a.id * 31 + b.id) % 97) AS checksum
FROM workload AS a INDEXED BY idx_workload_group_id
CROSS JOIN workload AS b INDEXED BY idx_workload_group_id
WHERE a.group_id < 100 AND b.group_id < 100"""
SELECT_ROWS = f"SELECT {', '.join(COLUMNS)} FROM workload ORDER BY id"
INSERT_ROW = f"INSERT INTO workload ({', '.join(COLUMNS)}) VALUES ({', '.join('?' for _ in COLUMNS)})"


def make_row(index):
    """生成与行数和运行时间无关的稳定记录，ID 从 1 开始。"""
    group = (index - 1) // 100
    text = f"合成记录{index:06d}，用于分页与长文本检查。"
    return (
        index, group, f"SYN-{index:08d}", f"测试记录-{index:06d}",
        ("active", "paused", "archived")[index % 3], f"category-{index % 8}",
        f"test-owner-{index % 50:02d}", f"region-{index % 6}",
        "2026-01-01T00:00:00Z", None if index % 5 == 0 else "2026-01-02T00:00:00Z",
        index % 5, index % 101, index * 137, index % 2, 1 + index % 4,
        "synthetic", f"tag-{index % 12}", f"本地测试 {index:06d}", text * 64,
        json.dumps({"group": group, "sample": index}, separators=(",", ":")),
        None if index % 4 else f"备注-{index:06d}",
        "2026-02-01T00:00:00Z" if index % 3 == 0 else None,
    )


def update_digest(digest, row):
    """使用固定列序和 UTF-8 JSON 计算逻辑摘要，避免依赖 SQLite 文件布局。"""
    digest.update(json.dumps(row, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
    digest.update(b"\n")


def new_path(path):
    """只接受现有父目录下的新绝对路径，拒绝覆盖和仓库内文件。"""
    if not path.is_absolute() or ".." in path.parts or not path.name:
        raise ValueError("路径必须是没有 .. 的新绝对路径")
    parent = path.parent.resolve(strict=True)
    if not parent.is_dir():
        raise ValueError("父路径必须是现有目录")
    repo = Path(__file__).resolve().parents[2]
    if parent == repo or repo in parent.parents:
        raise ValueError("请在仓库外创建独立数据库")
    return parent / path.name


def generate(path, size):
    """独占创建文件并按事务写入；失败时保留文件供检查。"""
    path = new_path(path)
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    os.close(fd)
    digest = hashlib.sha256()

    def rows():
        for index in range(1, size + 1):
            row = make_row(index)
            update_digest(digest, row)
            yield row

    with closing(sqlite3.connect(path)) as connection, connection:
        connection.executescript(SCHEMA)
        connection.executemany(INSERT_ROW, rows())
        connection.executemany(
            "INSERT INTO workload_meta VALUES (?, ?)",
            (("version", VERSION), ("rows", str(size)), ("sha256", digest.hexdigest())),
        )
    return path, digest.hexdigest()


def verify_cancel(connection):
    """中断正在执行的原生 SQLite 查询，并在同一连接执行下一条语句。"""
    started = threading.Event()

    def progress():
        started.set()
        return 0

    def interrupt():
        if started.wait(10):
            time.sleep(0.05)
            connection.interrupt()

    connection.set_progress_handler(progress, 1000)
    worker = threading.Thread(target=interrupt, daemon=True)
    worker.start()
    interrupted = False
    begin = time.monotonic()
    try:
        connection.execute(SLOW_SQL).fetchone()
    except sqlite3.OperationalError as error:
        code = getattr(error, "sqlite_errorcode", None)
        if code != 9 and not (code is None and str(error) == "interrupted"):
            raise
        interrupted = True
    finally:
        worker.join(timeout=11)
        connection.set_progress_handler(None, 0)
    if worker.is_alive() or not interrupted:
        raise ValueError("慢查询未收到 SQLite 中断")
    if connection.execute("SELECT 42").fetchone() != (42,):
        raise ValueError("中断后的连接无法执行查询")
    return time.monotonic() - begin


def verify(path):
    """只读核验结构、全部逻辑记录、两页结果和原生 SQLite 中断。"""
    if not path.is_absolute():
        raise ValueError("核验路径必须为绝对路径")
    uri = path.resolve(strict=True).as_uri() + "?mode=ro"
    connection = sqlite3.connect(uri, uri=True)
    try:
        meta = dict(connection.execute("SELECT key, value FROM workload_meta"))
        size = int(meta["rows"])
        if meta["version"] != VERSION or size not in SIZES:
            raise ValueError("负载版本或行数不受支持")
        columns = tuple(row[1] for row in connection.execute("PRAGMA table_info(workload)"))
        if columns != COLUMNS:
            raise ValueError("宽表列定义不匹配")
        indexes = {row[1] for row in connection.execute("PRAGMA index_list(workload)")}
        if not {"idx_workload_group_id", "idx_workload_status_id"} <= indexes:
            raise ValueError("负载索引缺失")
        digest = hashlib.sha256()
        count = 0
        for row in connection.execute(SELECT_ROWS):
            count += 1
            if row[0] != count:
                raise ValueError("记录 ID 不连续")
            update_digest(digest, row)
        if count != size or digest.hexdigest() != meta["sha256"]:
            raise ValueError("行数或逻辑摘要不匹配")
        first = connection.execute(PAGE_SQL + " LIMIT 101").fetchall()
        second = connection.execute(PAGE_SQL + " LIMIT 101 OFFSET 100").fetchall()
        if [row[0] for row in first] != list(range(1, 102)) or [row[0] for row in second] != list(range(101, 202)):
            raise ValueError("分页结果或下一页哨兵不匹配")
        cancel_seconds = verify_cancel(connection)
        print(f"行数={count} 列数={len(columns)} sha256={digest.hexdigest()}")
        print(f"分页=1..101、101..201 原生 SQLite 中断及同连接复用=通过 中断耗时={cancel_seconds:.3f}s")
    finally:
        connection.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    create = commands.add_parser("generate", help="创建新的本地数据库")
    create.add_argument("--size", type=int, choices=SIZES, required=True)
    create.add_argument("--path", type=Path, required=True)
    check = commands.add_parser("verify", help="只读核验现有负载")
    check.add_argument("--path", type=Path, required=True)
    commands.add_parser("queries", help="输出可复制到查询窗口的 SQL")
    args = parser.parse_args()
    try:
        if args.command == "generate":
            path, digest = generate(args.path, args.size)
            print(f"SQLite 路径：{path}\n逻辑 SHA-256：{digest}")
        elif args.command == "verify":
            verify(args.path)
        else:
            print(f"分页查询\n{PAGE_SQL};\n\n长文本查询\n{LONG_SQL};\n\n慢查询\n{SLOW_SQL};")
    except (OSError, ValueError, KeyError, sqlite3.Error) as error:
        print(f"失败：{error}。若文件已创建，请检查后自行处理。", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
