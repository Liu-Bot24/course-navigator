"""Calibrate navigation to block clocks and verified source quotes."""
from __future__ import annotations

import math
import re
from typing import Callable

from .learning_prompts import prompt
from .models import OutlineNode, TranscriptSegment


def add_index(system: str, user: str, lines: list[TranscriptSegment], window: int | None,
              estimate: Callable[[str], int], clock: Callable[[float], str]) -> tuple[str, str, list[TranscriptSegment]]:
    rules = prompt("outline_cues")
    available = ((window or 16384) - 7200 - estimate(system) - estimate(user) - estimate(rules)) * 3 // 4
    if not lines or len(lines) > available // 4:
        return system, user, []
    entries = ["\nNumbered transcript cues in this index:\n"]
    for i, line in enumerate(lines):
        entry = f"{i + 1}. [{clock(line.start)}] {' '.join(line.text.split())}\n"
        available -= estimate(entry) + 4
        if available < 0:
            return system, user, []
        entries.append(entry)
    return system + "\n\n" + rules, user + "".join(entries), lines


def validated_tree(entries: object) -> list[OutlineNode]:
    ids: set[str] = set()

    def valid(items: object) -> bool:
        if not isinstance(items, list):
            return False
        for entry in items:
            if not isinstance(entry, dict):
                return False
            key, title = entry.get("id"), entry.get("title")
            if not isinstance(key, str) or not key.strip() or key.strip() in ids:
                return False
            ids.add(key.strip())
            if not isinstance(title, str) or not title.strip() or not valid(entry.get("children", [])):
                return False
        return True

    if not entries or not valid(entries):
        raise ValueError("大纲为空、条目缺失或编号重复，请重新生成大纲。")
    return [OutlineNode.model_validate(entry) for entry in entries]


def calibrate(outline: list[OutlineNode], blocks: list[dict]) -> list[OutlineNode]:
    ranges = {b["id"]: (float(b["start"]), float(b["end"])) for b in blocks}

    def walk(node: OutlineNode) -> OutlineNode:
        children = [walk(child) for child in node.children]
        refs = [ranges[key] for key in re.findall(r"block-\d+", node.id) if key in ranges]
        if len(refs) > 1:
            matches = []
            for a, z in refs:
                whole = abs(a - node.start) < 1 and abs(z - node.end) < 1
                inside = not children and math.floor(a) <= node.start < node.end <= z and node.end > a
                if (whole or inside) and all(c.start >= a and c.end <= z for c in children):
                    matches.append((a, z))
            if len(matches) == 1:
                refs = matches
        refs = refs or [(c.start, c.end) for c in children] or [(node.start, node.end)]
        return node.model_copy(update={
            "children": children, "start": min(a for a, _ in refs), "end": max(z for _, z in refs),
        })

    return [walk(node) for node in outline]


def _position(raw: dict, node: OutlineNode, source: list[TranscriptSegment]) -> float | None:
    number, quote = raw.get("cue"), raw.get("quote")
    if type(number) is not int or not 1 <= number <= len(source) or not isinstance(quote, str):
        return None
    line = source[number - 1]
    phrase = " ".join(quote.split()).lower()
    if (node.start <= line.start < node.end and sum(c.isalnum() for c in phrase) >= 3
            and phrase in " ".join(line.text.split()).lower()):
        return line.start
    return None


def _locate(node: OutlineNode, entry: dict, source: list[TranscriptSegment], root: bool) -> float | None:
    start = _position(entry, node, source)
    for child, raw in zip(node.children, entry.get("children", []), strict=True):
        at = _locate(child, raw, source, False)
        if at is not None and node.start <= at < node.end:
            start = min(start, at) if start is not None else at
    if not root and start is not None:
        node.start = start
    return start


def _trim(node: OutlineNode, end: float) -> None:
    if node.end > end:
        node.end = end
        for child in node.children:
            _trim(child, end)


def _align(node: OutlineNode, floor: float) -> float:
    if node.start < floor < node.end:
        node.start = floor
    latest = node.start
    group_start, group_latest = 0, -math.inf
    for i, child in enumerate(node.children):
        last = _align(child, latest)
        latest = max(latest, last)
        if i and node.children[group_start].start != child.start:
            if group_latest < child.start:
                for prev in node.children[group_start:i]:
                    _trim(prev, child.start)
            group_start, group_latest = i, last
        else:
            group_latest = max(group_latest, last)
    return latest


def align_evidence(nodes: list[OutlineNode], entries: list[dict], source: list[TranscriptSegment]) -> None:
    if source:
        for node, raw in zip(nodes, entries, strict=True):
            _locate(node, raw, source, True)
            _align(node, node.start)
