"""Keep each caption once, finishing a split utterance only in the prose layers."""
from __future__ import annotations

from dataclasses import dataclass, replace
from typing import Callable

from .models import TimeRange, TranscriptSegment

_STOPS = ".?!。？！"
_CLOSE = "\"'”’」』)）】"
_CONTRAST = ("but ", "but,", "yet ", "yet,", "however,", "however ", "nevertheless,",
             "但", "可是", "不过", "不過", "然而", "しかし", "ただし", "でも")


def _cuts(text: str) -> list[int]:
    positions = []
    for i, char in enumerate(text):
        if char not in _STOPS:
            continue
        rest = text[i + 1:].lstrip(_CLOSE)
        if not rest.strip() or rest[0] in _STOPS:
            continue
        if char == ".":
            words = text[:i].split()
            word = words[-1] if words else ""
            numbered = word.isascii() and word.isdigit() and (
                len(words) == 1 or words[-2].lower() in ("chapter", "section", "part", "step"))
            if (not rest[0].isspace() or "." in word or len(word) == 1 or numbered
                    or word in ("Mr", "Ms", "Mrs", "Dr", "Prof", "St", "etc", "vs")
                    or rest.lstrip()[0].islower()):
                continue
        positions.append(len(text) - len(rest))
    return positions


def _finished(text: str) -> bool:
    tail = text.rstrip().rstrip(_CLOSE)
    return bool(tail) and tail[-1] in _STOPS


@dataclass(frozen=True)
class Cue:
    line: TranscriptSegment
    source: str
    translation: str

    def split(self, index: int) -> tuple[Cue, Cue] | None:
        src, dst = _cuts(self.source), _cuts(self.translation)
        if not src or len(src) != len(dst):
            return None
        i, j = src[index], dst[index]
        return (replace(self, source=self.source[:i], translation=self.translation[:j]),
                replace(self, source=self.source[i:].lstrip(), translation=self.translation[j:].lstrip()))


def _join(left: list[Cue], right: list[Cue]) -> None:
    a, b = left[-1], right[0]
    lead = b.source.lstrip()[:1]
    if (not 0 <= b.line.start - a.line.end <= 2 or not a.source.strip()
            or _finished(a.source) or _finished(a.translation)
            or not (lead.islower() or "\u3040" <= lead <= "\u30ff" or "\u4e00" <= lead <= "\u9fff")):
        return
    if parts := b.split(0):
        left.append(parts[0])
        right[0] = parts[1]
    elif parts := a.split(-1):
        left[-1] = parts[0]
        right.insert(0, parts[1])
    elif (len(right) > 1 and _finished(b.source) and _finished(b.translation)
          and not _cuts(b.source) and not _cuts(b.translation)):
        left.append(right.pop(0))


def _contrast(left: list[Cue], right: list[Cue], original: Cue) -> None:
    prev, first = left[-1], right[0]
    begins = first.source.lstrip().lower()
    if (prev.line is not first.line or first.line is not original.line or not prev.source.strip()
            or not prev.line.text.startswith(prev.source)
            or prev.line.text[len(prev.source):].lstrip() != first.source
            or begins.startswith("但凡") or not begins.startswith(_CONTRAST)):
        return
    length = 0
    for i, cue in enumerate(right[:2]):
        if i and not 0 <= cue.line.start - first.line.end <= 2:
            return
        length += len(cue.source) + len(cue.translation)
        if length > 600 or cue.line.end - first.line.start > 20:
            return
        if _cuts(cue.source) or _cuts(cue.translation):
            if parts := cue.split(0):
                left.extend(right[:i] + [parts[0]])
                right[:i + 1] = [parts[1]]
            return
        a, b = _finished(cue.source), _finished(cue.translation)
        if a or b:
            if a and b and i + 1 < len(right):
                left.extend(right[:i + 1])
                del right[:i + 1]
            return


@dataclass
class Passage:
    original: list[Cue]
    prose: list[Cue]
    recap: list[Cue]

    def chunks(self, layer: str) -> tuple[list[TranscriptSegment], list[TranscriptSegment]]:
        cues = {"all": self.original, "detailed": self.prose, "high": self.recap}[layer]
        return ([cue.line.model_copy(update={"text": cue.source}) for cue in cues],
                [cue.line.model_copy(update={"text": cue.translation}) for cue in cues])


def passages(source: list[TranscriptSegment], translation: list[TranscriptSegment],
             ranges: list[TimeRange], mode: str) -> list[Passage]:
    layer = "解读" if mode == "detailed" else "回顾"
    error = f"时间地图与字幕不匹配，无法完整生成{layer}。请先核对字幕并重新生成学习地图。"
    if (not ranges or any(r.end < r.start for r in ranges)
            or any(a.start >= b.start for a, b in zip(ranges, ranges[1:]))):
        raise ValueError(error)
    by_time: dict[str, TranscriptSegment | None] = {}
    for item in translation:
        key = f"{item.start:.2f}"
        by_time[key] = item if key not in by_time else None
    groups: list[list[Cue]] = [[] for _ in ranges]
    group = 0
    for i, line in enumerate(source):
        while group + 1 < len(ranges) and line.start >= ranges[group + 1].start:
            group += 1
        if not ranges[group].start - 1 <= line.start <= ranges[group].end + 1:
            raise ValueError(error)
        dest = translation[i] if i < len(translation) else None
        if not dest or (dest.start, dest.end) != (line.start, line.end):
            dest = by_time.get(f"{line.start:.2f}") or line
        groups[group].append(Cue(line, line.text, dest.text))
    if not all(groups):
        raise ValueError(error)
    result = [Passage(g, g.copy(), []) for g in groups]
    for left, right in zip(result, result[1:]):
        _join(left.prose, right.prose)
    if mode != "detailed":
        for p in result:
            p.recap = p.prose.copy()
        for left, right in zip(result, result[1:]):
            _contrast(left.recap, right.recap, right.original[0])
    return result


def neighbors(groups: list[Passage], index: int, room: int, estimate: Callable[[str], int]) -> str:
    if not groups or room <= 0:
        return ""
    room = min(room, 840)
    before = groups[index - 1].recap if index > 0 else []
    after = groups[index + 1].recap if index + 1 < len(groups) else []

    def side(cues: list[Cue], earlier: bool, limit: int) -> str:
        label = ("Earlier" if earlier else "Following") + " speech (context only)"
        available = min(limit, 420) - estimate(label) - 8
        text = []
        for cue in reversed(cues) if earlier else cues:
            if not (line := cue.source.strip()):
                continue
            available -= estimate(line) + 3
            if available < 0:
                break
            text.append(line)
        if earlier:
            text.reverse()
        return label + ": " + " ".join(" ".join(text).split()) if text else ""

    share = room // 2 if before and after else room
    left, right = side(before, True, share), side(after, False, share)
    if share < room and not right:
        left = side(before, True, room)
    if share < room and not left:
        right = side(after, False, room)
    return "\n".join(filter(None, (left, right)))
