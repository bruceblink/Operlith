"""开发计划检查器的解析、图校验和命令行测试。"""

import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("check-development-plan.py")
SPEC = importlib.util.spec_from_file_location("development_plan", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)

PLAN = """# 计划
## 开发顺序

| 编号 | 直接前置 | 工作与产出 | 完成条件 |
| --- | --- | --- | --- |
| 00 | — | 起点 | 固定基线 |
| 01 | 00 | 甲 | 完成甲 |
| 02 | 00 | 乙 | 完成乙 |
| 03 | 01、02 | 汇合 | 完成核验 |

```mermaid
flowchart LR
T00["00 起点"]
T01["01 甲"]
T02["02 乙"]
T00 --> T01
T00 --> T02
```

```mermaid
flowchart TB
T01["01 甲"]
T02["02 乙"]
T03["03 汇合"]
T01 --> T03
T02 --> T03
```
## 其他
| 编号 | 直接前置 | 工作与产出 | 完成条件 |
| --- | --- | --- | --- |
| 99 | — | 无关 | 无关 |
"""


class DevelopmentPlanTests(unittest.TestCase):
    def test_parallel_and_linear_orders(self):
        result = MODULE.validate_plan(PLAN)
        self.assertEqual(result.order, ("00", "01", "02", "03"))
        self.assertEqual(result.layers, (("00",), ("01", "02"), ("03",)))
        self.assertEqual(len(result.edges), 4)

    def test_linear_plan(self):
        plan = """## 开发顺序
| 编号 | 直接前置 | 工作与产出 | 完成条件 |
| --- | --- | --- | --- |
| 00 | — | 起点 | 完成 |
| 01 | 00 | 终点 | 完成 |
```mermaid
flowchart LR
T00["00 起点"]
T01["01 终点"]
T00 --> T01
```
"""
        result = MODULE.validate_plan(plan)
        self.assertEqual(result.layers, (("00",), ("01",)))

    def test_table_errors(self):
        cases = [
            (PLAN.replace("## 开发顺序", "## 其他顺序"), "开发顺序"),
            (PLAN.replace("| 02 | 00 |", "| 01 | 00 |"), "重复"),
            (PLAN.replace("| 02 | 00 |", "| 02 | 99 |"), "未知"),
            (PLAN.replace("| 02 | 00 |", "| 02 | 02 |"), "自环"),
            (PLAN.replace("| 03 | 01、02 |", "| 03 | 01,01 |"), "重复"),
            (PLAN.replace("| 02 | 00 |", "| 02 | 0 |"), "前置"),
            (PLAN.replace("| 02 | 00 |", "| 02 | — |"), "起点"),
            (PLAN.replace("| 03 | 01、02 |", "| 03 | 01 |"), "终点"),
        ]
        for text, message in cases:
            with self.subTest(message=message, text=text[:160]):
                with self.assertRaisesRegex(ValueError, message):
                    MODULE.validate_plan(text)

    def test_cycle_and_order(self):
        cycle = PLAN.replace("| 01 | 00 |", "| 01 | 03 |")
        with self.assertRaisesRegex(ValueError, "环"):
            MODULE.validate_plan(cycle)
        reversed_rows = PLAN.replace(
            "| 01 | 00 | 甲 | 完成甲 |\n| 02 | 00 | 乙 | 完成乙 |",
            "| 02 | 00 | 乙 | 完成乙 |\n| 01 | 00 | 甲 | 完成甲 |",
        )
        with self.assertRaisesRegex(ValueError, "顺序"):
            MODULE.validate_plan(reversed_rows)
        forward_dependency = PLAN.replace("| 01 | 00 |", "| 01 | 02 |")
        with self.assertRaisesRegex(ValueError, "顺序"):
            MODULE.validate_plan(forward_dependency)

    def test_graph_errors(self):
        cases = [
            (PLAN.replace('T01["01 甲"]', 'T01["01 其他"]', 1), "名称|标签"),
            (PLAN.replace("T02 --> T03", "T01 --> T03"), "重复"),
            (PLAN.replace("T02 --> T03", "T02 --> T99"), "未知|缺失"),
            (PLAN.replace("T02 --> T03", ""), "边"),
            (PLAN.replace('T02["02 乙"]\nT03["03 汇合"]', 'T03["03 汇合"]'), "节点"),
            (PLAN.replace("flowchart LR", "flowchart TD"), "flowchart"),
            (PLAN.replace("T02 --> T03", "T02 --> T02"), "自环"),
        ]
        for text, message in cases:
            with self.subTest(message=message):
                with self.assertRaisesRegex(ValueError, message):
                    MODULE.validate_plan(text)

    def test_cli_reports_errors_and_accepts_explicit_path(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "plan.md"
            path.write_text(PLAN, encoding="utf-8")
            result = subprocess.run([sys.executable, str(SCRIPT), str(path)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("并行层级", result.stdout)
            path.write_text(PLAN.replace("T02 --> T03", ""), encoding="utf-8")
            result = subprocess.run([sys.executable, str(SCRIPT), str(path)], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("边", result.stderr)

    def test_optional_svg_matches_table(self):
        linked = PLAN + "\n[总图](diagrams/01-development-plan.svg)\n"
        svg = """<svg xmlns="http://www.w3.org/2000/svg">
          <g id="T00" data-deps=""/>
          <g id="T01" data-deps="00"/>
          <g id="T02" data-deps="00"/>
          <g id="T03" data-deps="01 02"/>
        </svg>"""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaisesRegex(ValueError, "总图"):
                MODULE.validate_plan(linked, root)
            path = root / "diagrams" / "01-development-plan.svg"
            path.parent.mkdir()
            path.write_text(svg, encoding="utf-8")
            self.assertEqual(len(MODULE.validate_plan(linked, root).edges), 4)
            for invalid in [
                svg.replace('data-deps="01 02"', 'data-deps="01"'),
                svg.replace('id="T02"', 'id="T01"'),
                svg.replace('data-deps="00"', 'data-deps="99"', 1),
                "<svg>",
            ]:
                path.write_text(invalid, encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "总图"):
                    MODULE.validate_plan(linked, root)


if __name__ == "__main__":
    unittest.main()
