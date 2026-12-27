#!/usr/bin/env python3
"""生成独立的 Git 性能测试仓库，不读取用户 Git 配置或访问网络。"""

import argparse
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys


SIZES = (1_000, 10_000, 100_000)
MODIFIED = (0, 17, 103)
STAGED = 42


def object_path(index: int) -> Path:
    """按序号生成稳定路径；部分目录和文件名覆盖中文与长路径。"""
    module, remainder = divmod(index, 1_000)
    group, item = divmod(remainder, 100)
    directory = "中文分组-导航与筛选" if group % 3 == 0 else "group"
    name = "长路径-文件导航与刷新验证-" if item % 20 == 0 else "file-"
    base = Path("src") / f"module-{module:03d}" / f"{directory}-{group:02d}"
    if item == 0:
        base = base / ("long-path-" + "segment-" * 8) / ("导航验证-" + "目录" * 16)
    return base / f"{name}{item:03d}.txt"


def new_directory(path: Path) -> Path:
    """只接受现有目录下的新绝对路径，禁止在已有仓库内生成数据。"""
    if not path.is_absolute() or ".." in path.parts or not path.name:
        raise ValueError("目标须为不含 .. 的新绝对路径")
    if os.path.lexists(path):
        raise ValueError("目标已存在，请指定新的隔离目录")
    parent = path.parent.resolve(strict=True)
    if not parent.is_dir():
        raise ValueError("目标父路径须为现有目录")
    for ancestor in (parent, *parent.parents):
        if (ancestor / ".git").exists() or (
            (ancestor / "HEAD").is_file()
            and (ancestor / "objects").is_dir()
            and (ancestor / "refs").is_dir()
        ):
            raise ValueError("目标不能位于已有 Git 仓库内")
    return parent / path.name


def git_environment() -> dict[str, str]:
    """仅提供生成所需环境，隔离身份、配置、模板与协议设置。"""
    return {
        "PATH": os.defpath,
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_SYSTEM": os.devnull,
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_ATTR_NOSYSTEM": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_ALLOW_PROTOCOL": "",
        "GIT_AUTHOR_NAME": "Workload Generator",
        "GIT_AUTHOR_EMAIL": "workload@example.invalid",
        "GIT_COMMITTER_NAME": "Workload Generator",
        "GIT_COMMITTER_EMAIL": "workload@example.invalid",
        "GIT_AUTHOR_DATE": "2000-01-01T00:00:00+00:00",
        "GIT_COMMITTER_DATE": "2000-01-01T00:00:00+00:00",
        "LC_ALL": "C",
    }


def run_git(git: str, repo: Path, *args: str) -> None:
    """运行本地 Git 内置命令，失败时停止生成。"""
    subprocess.run(
        [
            git,
            "-c", f"core.hooksPath={os.devnull}",
            "-c", f"core.attributesFile={os.devnull}",
            "-c", f"core.excludesFile={os.devnull}",
            "-c", "commit.gpgsign=false",
            *args,
        ],
        cwd=repo,
        env=git_environment(),
        check=True,
        stdout=subprocess.DEVNULL,
    )


def write_objects(repo: Path, count: int) -> None:
    """创建顺序固定的文件，减少重复创建父目录的开销。"""
    previous = None
    for index in range(count):
        path = repo / object_path(index)
        if path.parent != previous:
            path.parent.mkdir(parents=True, exist_ok=True)
            previous = path.parent
        path.write_bytes(f"object {index:06d}\n".encode("utf-8"))


def generate(git: str, repo: Path, count: int) -> None:
    """先提交固定基线，再留下三个未暂存、一个暂存和一个未跟踪文件。"""
    repo.mkdir()  # 原子拒绝并发创建的同名目录。
    run_git(git, repo, "init", "--quiet", "--template=", "--initial-branch=main")
    write_objects(repo, count)
    run_git(git, repo, "add", "--all")
    run_git(git, repo, "commit", "--quiet", "-m", "Add fixed workload")
    for index in (*MODIFIED, STAGED):
        (repo / object_path(index)).write_bytes(
            f"object {index:06d}\nchanged {index:06d}\n".encode("utf-8")
        )
    run_git(git, repo, "add", "--", str(object_path(STAGED)))
    (repo / "untracked.txt").write_bytes(b"untracked workload\n")


def print_commands(repo: Path, count: int) -> None:
    """输出可复制的预览及现有基准命令；预览状态目录也须为新目录。"""
    quote = shlex.quote
    state = repo.with_name(f"{repo.name}-preview-state")
    path = object_path(MODIFIED[0]).as_posix()
    print(f"仓库：{repo}")
    print(f"已跟踪文件：{count}；未暂存修改：{len(MODIFIED)}；暂存修改：1；未跟踪文件：1")
    print(f"筛选长中文路径：{path}")
    print("在项目根目录运行原生预览（POSIX shell）：")
    print(
        "cargo run --locked -p operlith-bin --example git-workbench-preview -- "
        f"--repo {quote(str(repo))} --state-dir {quote(str(state))}"
    )
    print("在项目根目录运行现有 Release 基准：")
    print(
        f"OPERLITH_PERF_REPO={quote(str(repo))} OPERLITH_PERF_PATH={quote(path)} "
        f"OPERLITH_PERF_DIFF_PATH={quote(path)} OPERLITH_PERF_FILE_PATH={quote(path)} "
        "cargo test --release --locked -p operlith-infra-git --test performance -- --ignored --nocapture"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--size", type=int, choices=SIZES, required=True, help="已跟踪文件数量")
    parser.add_argument("--directory", type=Path, required=True, help="新的绝对目录，父目录须已存在")
    args = parser.parse_args()
    try:
        repo = new_directory(args.directory)
        git = shutil.which("git")
        if git is None:
            raise ValueError("未找到 Git")
        generate(str(Path(git).resolve()), repo, args.size)
        print_commands(repo, args.size)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"生成失败：{error}。若目录已创建，请检查后自行清理。", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
