#!/usr/bin/env python3
"""检查开发顺序表和 Mermaid 依赖图，输出线性顺序与并行层级。"""

import argparse
from dataclasses import dataclass
from graphlib import CycleError, TopologicalSorter
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

HEADER = ("编号", "直接前置", "工作与产出", "完成条件")
NODE = re.compile(r'T([0-9]{2})\["([0-9]{2}) (.+)"\]')
EDGE = re.compile(r"T([0-9]{2})\s+-->\s+T([0-9]{2})")
FENCE = re.compile(r"\s*```([A-Za-z0-9_-]*)\s*")
SVG_LINK = re.compile(r"\]\((?P<path>(?:\./)?diagrams/01-development-plan\.svg)(?:#[^)]*)?\)")


@dataclass(frozen=True)
class PlanResult:
    order: tuple
    layers: tuple
    edges: frozenset


def section_lines(text):
    lines = text.splitlines()
    starts = [i for i, line in enumerate(lines) if line.strip() == "## 开发顺序"]
    if len(starts) != 1:
        raise ValueError("必须有且仅有一个开发顺序章节")
    start = starts[0] + 1
    end = next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))
    return lines[start:end]


def separate_blocks(lines):
    plain, graphs = [], []
    language, block = None, []
    for line in lines:
        fence = FENCE.fullmatch(line)
        if fence:
            if language is None:
                language, block = fence[1], []
            elif fence[1] == "":
                if language == "mermaid":
                    graphs.append(block)
                language = None
            else:
                raise ValueError("代码块围栏不匹配")
        elif language is None:
            plain.append(line)
        else:
            block.append(line)
    if language is not None:
        raise ValueError("代码块未结束")
    return plain, graphs


def cells(line):
    line = line.strip()
    if not line.startswith("|") or not line.endswith("|"):
        return ()
    return tuple(cell.strip() for cell in line[1:-1].split("|"))


def parse_table(lines):
    headers = [i for i, line in enumerate(lines) if cells(line) == HEADER]
    if len(headers) != 1:
        raise ValueError("必须有且仅有一个开发顺序表")
    start = headers[0] + 1
    separator = cells(lines[start]) if start < len(lines) else ()
    if len(separator) != 4 or not all(re.fullmatch(r":?-{3,}:?", cell) for cell in separator):
        raise ValueError("开发顺序表缺少分隔行")
    dependencies = {}
    for line in lines[start + 1:]:
        if not line.strip().startswith("|"):
            break
        row = cells(line)
        if len(row) != 4 or not all(row) or not re.fullmatch(r"[0-9]{2}", row[0]):
            raise ValueError(f"开发顺序表行格式错误：{line.strip()}")
        node, previous = row[:2]
        if node in dependencies:
            raise ValueError(f"重复编号 {node}")
        parts = [] if previous == "—" else [part.strip() for part in re.split(r"[,，、]", previous)]
        if any(not re.fullmatch(r"[0-9]{2}", part) for part in parts):
            raise ValueError(f"{node} 的前置编号格式错误")
        if len(set(parts)) != len(parts):
            raise ValueError(f"{node} 的前置编号重复")
        dependencies[node] = tuple(parts)
    if len(dependencies) < 2:
        raise ValueError("开发顺序表至少需要两个节点")
    return dependencies


def parse_graphs(graphs):
    if not graphs:
        raise ValueError("缺少 Mermaid 依赖图")
    labels, edges = {}, set()
    for graph in graphs:
        lines = [line.strip() for line in graph if line.strip()]
        if not lines or lines[0] not in ("flowchart LR", "flowchart TB"):
            raise ValueError("Mermaid 必须使用 flowchart LR 或 flowchart TB")
        local, local_edges = set(), []
        for line in lines[1:]:
            node, edge = NODE.fullmatch(line), EDGE.fullmatch(line)
            if node:
                identifier, label_id, label = node.groups()
                if identifier != label_id:
                    raise ValueError(f"节点 {identifier} 的标签编号不一致")
                if identifier in local:
                    raise ValueError(f"图内重复节点 {identifier}")
                if identifier in labels and labels[identifier] != label:
                    raise ValueError(f"节点 {identifier} 的名称不一致")
                local.add(identifier)
                labels[identifier] = label
            elif edge:
                local_edges.append(edge.groups())
            else:
                raise ValueError(f"无法识别 Mermaid 行：{line}")
        for source, target in local_edges:
            if source not in local or target not in local:
                raise ValueError(f"图中边引用未知或缺失节点 {source} -> {target}")
            if source == target:
                raise ValueError(f"图中自环 {source}")
            if (source, target) in edges:
                raise ValueError(f"重复边 {source} -> {target}")
            edges.add((source, target))
    return labels, edges


def parallel_layers(dependencies):
    sorter = TopologicalSorter(dependencies)
    try:
        sorter.prepare()
    except CycleError as error:
        raise ValueError(f"开发顺序存在环：{' → '.join(error.args[1])}") from error
    roots = [node for node, previous in dependencies.items() if not previous]
    sources = {source for previous in dependencies.values() for source in previous}
    sinks = set(dependencies) - sources
    if len(roots) != 1 or roots[0] != "00":
        raise ValueError("必须有唯一的 00 起点")
    if len(sinks) != 1:
        raise ValueError("必须有唯一的汇合终点")
    layers = []
    while sorter.is_active():
        ready = tuple(sorted(sorter.get_ready()))
        layers.append(ready)
        sorter.done(*ready)
    return tuple(layers)


def validate_svg(path, dependencies):
    try:
        root = ET.parse(path).getroot()
    except (OSError, ET.ParseError) as error:
        raise ValueError(f"无法读取总图 {path}：{error}") from error
    registered = {}
    for element in root.iter():
        if element.tag.rsplit("}", 1)[-1] != "g":
            continue
        identifier = element.get("id", "")
        if not re.fullmatch(r"T[0-9]{2}", identifier):
            if "data-deps" in element.attrib:
                raise ValueError(f"总图节点编号错误：{identifier}")
            continue
        node = identifier[1:]
        if node in registered or "data-deps" not in element.attrib:
            raise ValueError(f"总图节点重复或缺少前置登记：{node}")
        previous = element.get("data-deps", "").split()
        if len(set(previous)) != len(previous) or any(not re.fullmatch(r"[0-9]{2}", p) for p in previous):
            raise ValueError(f"总图节点 {node} 的前置编号错误")
        registered[node] = set(previous)
    expected = {node: set(previous) for node, previous in dependencies.items()}
    if registered != expected:
        different = sorted(node for node in set(registered) | set(expected)
                           if registered.get(node) != expected.get(node))
        raise ValueError(f"总图与表格的节点或前置不一致：{different}")


def validate_plan(text, base_dir=None):
    plain, graphs = separate_blocks(section_lines(text))
    dependencies = parse_table(plain)
    nodes = tuple(dependencies)
    if nodes != tuple(f"{i:02}" for i in range(len(nodes))):
        raise ValueError("表格编号须从 00 开始连续递增，顺序不合法")
    edges = set()
    for target, previous in dependencies.items():
        for source in previous:
            if source not in dependencies:
                raise ValueError(f"{target} 引用未知前置 {source}")
            if source == target:
                raise ValueError(f"表格自环 {source}")
            edges.add((source, target))
    layers = parallel_layers(dependencies)
    if any(source > target for source, target in edges):
        raise ValueError("前置编号必须早于任务，顺序不合法")
    labels, graph_edges = parse_graphs(graphs)
    if set(labels) != set(nodes):
        raise ValueError(f"图表节点不一致，缺失 {sorted(set(nodes) - set(labels))}，未知 {sorted(set(labels) - set(nodes))}")
    if graph_edges != edges:
        raise ValueError(f"图表边不一致，缺失 {sorted(edges - graph_edges)}，未知 {sorted(graph_edges - edges)}")
    for link in SVG_LINK.finditer(text):
        if base_dir is None:
            raise ValueError("检查总图需要开发计划所在目录")
        validate_svg(Path(base_dir) / link["path"], dependencies)
    return PlanResult(nodes, layers, frozenset(edges))


def main():
    default = Path(__file__).resolve().parent.parent / "docs" / "01-development-plan.md"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", nargs="?", type=Path, default=default, help="开发计划 Markdown 路径")
    args = parser.parse_args()
    try:
        result = validate_plan(args.plan.read_text(encoding="utf-8"), args.plan.parent)
    except (OSError, UnicodeError, ValueError) as error:
        print(f"开发计划检查失败：{error}", file=sys.stderr)
        return 1
    print(f"节点 {len(result.order)}，边 {len(result.edges)}")
    print("线性拓扑序：" + " → ".join(result.order))
    print("可并行层级：")
    for index, layer in enumerate(result.layers):
        print(f"{index + 1}. {'、'.join(layer)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
