"""核对两个独立本机 Engine 的事件与请求隔离。"""

import argparse
import os
from pathlib import Path
import re
import runpy
import stat

LAB = Path(__file__).resolve().parent
common = runpy.run_path(str(LAB / "run-stats-restart.py"))
TEST = "view::endpoint_switch_live_tests::engines_tests::real_distinct_engines_keep_events_and_requests_isolated"


def second_socket(value):
    path = Path(value)
    if not re.fullmatch(r"/private/tmp/ol08vm\.[A-Za-z0-9]+/lima/engine-b/sock/docker\.sock", str(path)):
        raise ValueError("需要专属 Lima Engine socket 路径")
    root = path.parents[3]
    directory = root.lstat()
    info = path.lstat()
    if (path.resolve(strict=True) != path or not stat.S_ISDIR(directory.st_mode)
            or directory.st_uid != os.getuid() or stat.S_IMODE(directory.st_mode) != 0o700
            or not stat.S_ISSOCK(info.st_mode) or info.st_uid != os.getuid()):
        raise ValueError("第二 Engine socket 身份或权限无效")
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=common["COMMON"]["absolute"], default=common["SOURCE"])
    parser.add_argument("--target-dir", type=common["COMMON"]["absolute"], required=True)
    parser.add_argument("--second-socket", type=second_socket, required=True)
    args = parser.parse_args()
    common["execute"](args.source_root, args.target_dir, test_name=TEST,
                      proxy_script="endpoint_proxy.py", evidence="distinct-engine-evidence",
                      second_socket=args.second_socket)


if __name__ == "__main__":
    main()
