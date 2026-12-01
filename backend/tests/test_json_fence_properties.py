"""Serialization and fence grammar shared by study generation and ASR repair."""
import json
from itertools import product

import pytest

from course_navigator.ai import _loads_json_content


def wrapped_values():
    notes = ["a", 'quoted "雪"', "before\n```python\nprint(1)\n```\nafter", "x```c# y"]
    for note in notes:
        for value in [note, [note, None], {"notes": note, "steps": [note]}, 17, False]:
            data = json.dumps(value, ensure_ascii=False)
            yield data, value
            for newline, opener, footer in product(
                ["\n", "\r", "\r\n"], ["```", "```json"],
                ["```", "``` Done.", "```\nNotes:\n```text\nother\n```"],
            ):
                yield newline.join(["Result", opener, data, footer.replace("\n", newline)]), value


def unfinished_blocks():
    for newline, tag, tail, value in product(
        ["\n", "\r", "\r\n"], ["text", " text", "c#", 'python title="x.py"'],
        ["", "\ntext", "\ntext\n```"], [{"n": 1}, ["code ```"]]
    ):
        yield newline.join(["```json", json.dumps(value), "```" + tag]) + tail.replace("\n", newline)


def test_serialized_values_survive_wrapping_and_trailing_blocks():
    for content, value in wrapped_values():
        assert _loads_json_content(content) == value, repr(content)


def test_next_opener_never_completes_an_unclosed_value():
    for content in unfinished_blocks():
        with pytest.raises(json.JSONDecodeError):
            _loads_json_content(content)


def test_fence_diagnostics_keep_the_location_shown_on_failed_repair():
    for newline, tag in product(["\n", "\r", "\r\n"], ["text", " text", "c#"]):
        unclosed = newline.join(["```json", '{"a":}'])
        other_block = newline.join(["```json", '{"a":1}', "```" + tag, "ignored", "```"])
        for content, expected in [(unclosed, ("Expecting value", 1, 1)), (other_block, ("Extra data", 2, 1))]:
            with pytest.raises(json.JSONDecodeError) as exc:
                _loads_json_content(content)
            assert (exc.value.msg, exc.value.lineno, exc.value.colno) == expected
