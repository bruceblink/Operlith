#!/usr/bin/env python3
"""交替测量两个已编译的 macOS Release 测试版本。不会编译或打开窗口。"""

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location(
    "p0_baseline", Path(__file__).with_name("p0-macos-baseline.py")
)
baseline = importlib.util.module_from_spec(spec)
spec.loader.exec_module(baseline)


def git_bytes(*args):
    return subprocess.run(
        ["git", *args], cwd=baseline.ROOT, check=True, capture_output=True
    ).stdout


def verify_source(source, revision):
    """核对导出文件与 Git 提交的内容，拒绝混用源码目录。"""
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("版本必须是完整的 Git 提交标识")
    actual = git_bytes("rev-parse", "--verify", revision + "^{commit}").decode().strip()
    if actual != revision:
        raise ValueError("版本不是提交标识")
    entries = git_bytes("ls-tree", "-rz", revision).split(b"\0")
    tracked = set()
    for entry in filter(None, entries):
        header, raw_path = entry.split(b"\t", 1)
        mode, kind, expected = header.split()
        relative = os.fsdecode(raw_path)
        tracked.add(relative)
        path = source / relative
        if kind != b"blob":
            raise ValueError(f"无法核对导出项 {path}")
        if mode == b"120000":
            if not path.is_symlink():
                raise ValueError(f"符号链接不匹配 {path}")
            data = os.fsencode(os.readlink(path))
        else:
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"文件不存在或类型不匹配 {path}")
            data = path.read_bytes()
        digest = hashlib.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest()
        if digest.encode() != expected:
            raise ValueError(f"文件与提交不一致 {path}")
    for directory, dirs, files in os.walk(source, followlinks=False):
        for name in files + [name for name in dirs if (Path(directory) / name).is_symlink()]:
            relative = str((Path(directory) / name).relative_to(source))
            if relative not in tracked:
                raise ValueError(f"导出目录含未跟踪文件 {relative}")


def read_artifacts(path, source, target):
    """只接受已成功结束且来自指定源码和输出目录的测试产物。"""
    artifacts = {}
    finished = False
    for line in path.read_text().splitlines():
        item = json.loads(line)
        if item.get("reason") == "build-finished":
            finished = item.get("success") is True
        if item.get("reason") != "compiler-artifact" or not item.get("executable"):
            continue
        if not item.get("profile", {}).get("test"):
            continue
        manifest = Path(item["manifest_path"]).resolve()
        src = Path(item["target"]["src_path"]).resolve()
        binary = Path(item["executable"]).resolve()
        if not manifest.is_relative_to(source) or not src.is_relative_to(source):
            raise ValueError(f"源码路径不属于指定版本 {manifest}")
        if not binary.is_relative_to(target / "release") or not binary.is_file():
            raise ValueError(f"测试产物不属于指定版本 {binary}")
        name = item["target"]["name"]
        if name in artifacts:
            raise ValueError(f"重复的测试产物 {name}")
        artifacts[name] = (binary, manifest.parent)
    if not finished:
        raise ValueError(f"编译未成功完成 {path}")
    return artifacts


def load_version(root, name, target):
    source = (root / name).resolve()
    revision = (root / f"{name}.sha").read_text().strip()
    verify_source(source, revision)
    artifacts = {}
    for kind in ("lib", "git", "sqlite"):
        for key, value in read_artifacts(root / f"{name}-{kind}.jsonl", source, target).items():
            if key in artifacts:
                raise ValueError(f"重复的测试产物 {key}")
            artifacts[key] = value
    return revision, artifacts


def test_source(crate, name):
    pattern = re.compile(r"(?ms)^\s*(?:async )?fn\s+" + re.escape(name) + r"\s*\(.*?^}")
    matches = []
    for path in crate.rglob("*.rs"):
        content = path.read_text()
        match = pattern.search(content)
        if match:
            matches.append((path, match[0].strip()))
    if len(matches) != 1:
        return None
    path, body = matches[0]
    return (path.relative_to(crate), hashlib.sha256(body.encode()).hexdigest(),
            hashlib.sha256(path.read_bytes()).hexdigest())


def binary_digest(path):
    digest = hashlib.sha256()
    with path.open("rb") as binary:
        for chunk in iter(lambda: binary.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def compare_summary(base, current, field, scale=1):
    """计划中的复查条件对每批和每个指标独立计算。"""
    def values(samples):
        if field.startswith("sqlite_"):
            count = field.removeprefix("sqlite_")
            return [sample["sqlite_first_page_ns"][count] / scale for sample in samples]
        return [sample[field] / scale for sample in samples]

    before, after = values(base), values(current)
    from statistics import median
    baseline_median = median(before)
    candidate_median = median(after)
    tolerance = max(max(before) - min(before), baseline_median * 0.1)
    high_count = sum(value > baseline_median for value in after)
    return {"base_median": baseline_median, "current_median": candidate_median,
            "threshold": tolerance, "higher_samples": high_count,
            "requires_recheck": high_count >= 4 and candidate_median - baseline_median > tolerance}


def run_pair(root, targets, rounds=5):
    versions = {name: load_version(root, name, target.resolve())
                for name, target in targets.items()}
    if versions["base"][0] == versions["current"][0]:
        raise ValueError("基线和候选提交相同")
    cases = {}
    digests = {}
    for label, artifact, suffix, ignored in baseline.CASES:
        pair = {}
        for name, (_, artifacts) in versions.items():
            binary, crate = artifacts[artifact]
            test = baseline.find_test(binary, suffix)
            pair[name] = (binary, test, test_source(crate, suffix))
        if os.path.samefile(pair["base"][0], pair["current"][0]):
            raise ValueError(f"{label} 的两个版本使用同一二进制文件")
        for binary, _, _ in pair.values():
            if binary not in digests:
                digests[binary] = binary_digest(binary)
        if digests[pair["base"][0]] == digests[pair["current"][0]]:
            raise ValueError(f"{label} 的两个二进制内容完全相同")
        # 文件有变更时保守标记。测试依赖的行为仍需人工核对。
        base_source, current_source = pair["base"][2], pair["current"][2]
        if base_source is None or current_source is None:
            comparison = "test_source_unknown"
        elif pair["base"][1] != pair["current"][1] or base_source[:2] != current_source[:2]:
            comparison = "test_changed"
        elif base_source[2] != current_source[2]:
            comparison = "test_unchanged_file_changed"
        else:
            comparison = "test_file_unchanged"
        cases[label] = {"pair": pair, "ignored": ignored, "comparison": comparison}
    report = {"scope": "完整测试进程耗时与峰值内存，SQLite 首屏为驱动耗时，均不含屏幕可见时延",
              "versions": {name: value[0] for name, value in versions.items()},
              "rounds_per_batch": rounds, "cases": {}}
    with tempfile.TemporaryDirectory(prefix="operlith-paired-") as temporary:
        env = baseline.isolated_environment()
        for size in (10000, 100000):
            path = Path(temporary) / f"{size}.sqlite3"
            baseline.run_checked([sys.executable, "scripts/db-test/sqlite_workload.py", "generate",
                                  "--size", str(size), "--path", str(path)])
            env[f"OPERLITH_SQLITE_WORKLOAD_{size // 1000}K"] = str(path)
        for label, case in cases.items():
            batches = []
            for batch in range(2):
                samples = {"base": [], "current": []}
                for index in range(rounds):
                    order = ("base", "current") if (index + batch) % 2 == 0 else ("current", "base")
                    for name in order:
                        binary, test, _ = case["pair"][name]
                        samples[name].append(baseline.sample(binary, test, case["ignored"], env))
                summary = {name: baseline.summarize(items) for name, items in samples.items()}
                metrics = {}
                if case["comparison"] in ("test_file_unchanged", "test_unchanged_file_changed"):
                    metrics["wall_ms"] = compare_summary(samples["base"], samples["current"], "wall_seconds", 0.001)
                    metrics["peak_rss_bytes"] = compare_summary(samples["base"], samples["current"], "peak_rss_bytes")
                    if label == "sqlite_10k_and_100k":
                        for size in ("10000", "100000"):
                            metrics[f"sqlite_{size}_ms"] = compare_summary(
                                samples["base"], samples["current"], f"sqlite_{size}", 1_000_000)
                batches.append({"samples": samples, "summary": summary, "metrics": metrics})
            report["cases"][label] = {"source_comparison": case["comparison"],
                                      "tests": {name: item[1] for name, item in case["pair"].items()},
                                      "batches": batches}
            print(f"完成 {label}", flush=True)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True, help="包含 base/current 和 Cargo JSON 的目录")
    parser.add_argument("--base-target", type=Path, help="基线 Cargo 输出目录，默认 root")
    parser.add_argument("--current-target", type=Path, help="候选 Cargo 输出目录，默认 root/candidate")
    parser.add_argument("--output", type=Path, required=True, help="不存在的 JSON 报告路径")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("需要 macOS")
    if args.output.exists() or not args.output.parent.is_dir():
        parser.error("输出必须是现有目录内的新文件")
    root = args.root.resolve()
    targets = {"base": args.base_target or root, "current": args.current_target or root / "candidate"}
    report = run_pair(root, targets)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2, ensure_ascii=False)
        output.write("\n")
    print(f"报告已写入 {args.output}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(f"性能对比失败：{error}")
