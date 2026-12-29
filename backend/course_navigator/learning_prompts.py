"""Use the same checked-in templates as the Rust service for reference runs."""

from functools import lru_cache
from pathlib import Path

_TEMPLATES = Path(__file__).resolve().parents[2] / "rust" / "server" / "src" / "ai" / "prompts"


@lru_cache(maxsize=None)
def _template(name: str) -> str:
    return (_TEMPLATES / f"{name}.txt").read_text(encoding="utf-8")


def prompt(name: str, *args: object) -> str:
    # Only the template is formatted. Course text never becomes an instruction
    # to the formatter, even when a transcript contains braces or JSON.
    return _template(name).format(*args)
