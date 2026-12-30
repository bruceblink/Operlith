"""复现专属 C0 容器的重复乱序事件与列表补读。"""

import argparse
from pathlib import Path
import runpy

LAB = Path(__file__).resolve().parent
common = runpy.run_path(str(LAB / "run-stats-restart.py"))
TEST = "view::event_recovery_live_tests::replay_tests::real_replayed_events_reconcile_one_held_list"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=common["COMMON"]["absolute"], default=common["SOURCE"])
    parser.add_argument("--target-dir", type=common["COMMON"]["absolute"], required=True)
    args = parser.parse_args()
    common["execute"](args.source_root, args.target_dir, test_name=TEST, proxy_script="replay_proxy.py",
                      evidence="event-replay-evidence", replay=True)


if __name__ == "__main__":
    main()
