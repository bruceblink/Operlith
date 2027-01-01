"""验证事件订阅正常时，列表返回未分类的 HTTP 错误后能自动恢复或手动重读。"""

import argparse
from pathlib import Path
import runpy

common = runpy.run_path(str(Path(__file__).resolve().with_name("run-stats-restart.py")))
TEST = "view::event_recovery_live_tests::real_list_unknown_response_recovers_with_live_subscription"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-dir", type=common["COMMON"]["absolute"], required=True)
    args = parser.parse_args()
    common["execute"](common["SOURCE"], args.target_dir, test_name=TEST,
                      evidence="list-error-evidence")
