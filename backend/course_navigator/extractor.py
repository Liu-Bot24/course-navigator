"""Standalone yt-dlp selection and launcher-only updates (no HTTP endpoint)."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import zipfile
from contextlib import contextmanager
from contextvars import ContextVar
from pathlib import Path
from urllib.request import Request, urlopen
from uuid import uuid4

from filelock import FileLock, Timeout

from .processes import resolve_tool, run_hidden

ROOT_ENV = "COURSE_NAVIGATOR_EXTRACTOR_DIR"
BUNDLED = "bundled"
WINDOWS = sys.platform == "win32"
PROGRAM = "yt-dlp.exe" if WINDOWS else "yt-dlp"
ASSET = "yt-dlp_win.zip" if WINDOWS else "yt-dlp_macos"
VERSION = r"[0-9]{4}\.[0-9]{2}\.[0-9]{2}(?:\.[0-9]+)?"
DIRECTORY = re.compile(VERSION + r"-[a-f0-9]{32}")
_PIN: ContextVar[str | None] = ContextVar("extractor", default=None)


def _read(root: Path) -> tuple[str, str | None]:
    try:
        data = json.loads((root / "state.json").read_text(encoding="utf-8"))
    except FileNotFoundError:
        return BUNDLED, None
    active, previous = data["active"], data.get("previous")
    for key in [active, *([previous] if previous is not None else [])]:
        if key != BUNDLED and not DIRECTORY.fullmatch(key):
            raise ValueError("提取器版本记录无效")
    return active, previous


def _program(root: Path, key: str) -> str:
    if key == BUNDLED:
        return str(resolve_tool("yt-dlp") or "yt-dlp")
    return str(root / key / PROGRAM)


def extractor_binary() -> str:
    if pinned := _PIN.get():
        return pinned
    if location := os.getenv(ROOT_ENV):
        root = Path(location)
        return _program(root, _read(root)[0])
    return str(resolve_tool("yt-dlp") or "yt-dlp")


def _retire(root: Path, key: str) -> None:
    # Called under state.lock. A process crash releases the OS lock on its lease.
    if key == BUNDLED or key in _read(root):
        return
    folder = root / key
    for marker in folder.glob(".using-*"):
        try:
            with FileLock(marker, timeout=0):
                pass
        except Timeout:
            return
        marker.unlink(missing_ok=True)
    shutil.rmtree(folder, ignore_errors=True)


@contextmanager
def pin_extractor():
    """Keep retries, metadata, subtitles and ASR on the same executable."""
    location = os.getenv(ROOT_ENV)
    if not location or _PIN.get():
        yield
        return
    root = Path(location)
    root.mkdir(parents=True, exist_ok=True)
    lease = None
    with FileLock(root / "state.lock"):
        key, _ = _read(root)
        binary = _program(root, key)
        if key != BUNDLED:
            marker = root / key / (".using-" + uuid4().hex)
            lease = FileLock(marker)
            lease.acquire()
    token = _PIN.set(binary)
    try:
        yield
    finally:
        _PIN.reset(token)
        if lease:
            with FileLock(root / "state.lock"):
                lease.release()
                marker.unlink(missing_ok=True)
                _retire(root, key)


def _version(binary: str) -> str:
    result = run_hidden([binary, "--ignore-config", "--version"], capture_output=True,
                        text=True, timeout=30, check=True)
    value = result.stdout.strip()
    if not re.fullmatch(VERSION, value):
        raise ValueError("视频提取器自检失败")
    return value


def _download(url: str, limit: int) -> bytes:
    request = Request(url, headers={"User-Agent": "Course-Navigator-Launcher"})
    with urlopen(request, timeout=60) as response:
        if not response.geturl().startswith("https://"):
            raise ValueError("下载地址必须使用 HTTPS")
        data = response.read(limit + 1)
        if len(data) > limit:
            raise ValueError("下载文件过大")
        return data


def _install(root: Path, version: str) -> str:
    if not re.fullmatch(VERSION, version):
        raise ValueError("官方发布版本无效")
    base = f"https://github.com/yt-dlp/yt-dlp/releases/download/{version}/"
    sums = _download(base + "SHA2-256SUMS", 1024 * 1024).decode()
    matches = re.findall(r"^([a-fA-F0-9]{64})[ \t]+\*?" + re.escape(ASSET) + r"\r?$", sums, re.M)
    if len(matches) != 1:
        raise ValueError("官方校验清单缺失或重复")
    data = _download(base + ASSET, 128 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != matches[0].lower():
        raise ValueError("视频提取器 SHA-256 校验失败")
    key = version + "-" + uuid4().hex
    target = root / key
    target.mkdir()
    try:
        if WINDOWS:
            from io import BytesIO
            with zipfile.ZipFile(BytesIO(data)) as archive:
                archive.extractall(target)
            if not (target / "_internal/yt_dlp_ejs/yt/solver/core.min.js").is_file():
                raise ValueError("视频提取器缺少内置 EJS")
        else:
            (target / PROGRAM).write_bytes(data)
            (target / PROGRAM).chmod(0o755)
        if _version(str(target / PROGRAM)) != version:
            raise ValueError("视频提取器版本与官方发布不一致")
        return key
    except BaseException:
        shutil.rmtree(target, ignore_errors=True)
        raise


def _switch(root: Path, key: str, previous: str) -> None:
    with FileLock(root / "state.lock"):
        with tempfile.NamedTemporaryFile(dir=root, delete=False, mode="w", encoding="utf-8") as file:
            json.dump({"active": key, "previous": previous}, file)
            file.flush()
            os.fsync(file.fileno())
        pending = Path(file.name)
        try:
            pending.replace(root / "state.json")
        finally:
            pending.unlink(missing_ok=True)
        for folder in root.iterdir():
            if DIRECTORY.fullmatch(folder.name):
                _retire(root, folder.name)


def change_version(root: Path, rollback: bool) -> str:
    root.mkdir(parents=True, exist_ok=True)
    with FileLock(root / "update.lock", timeout=0):
        active, previous = _read(root)
        if rollback:
            if not previous:
                raise ValueError("暂无可回退的版本")
            version = _version(_program(root, previous))
            _switch(root, previous, active)
            return f"已回退到 {version}"
        latest = json.loads(_download("https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest",
                                      2 * 1024 * 1024))["tag_name"]
        if not re.fullmatch(VERSION, latest):
            raise ValueError("官方发布版本无效")
        current = _version(_program(root, active))
        if tuple(map(int, current.split("."))) >= tuple(map(int, latest.split("."))):
            return f"当前已是最新版本 {current}"
        key = _install(root, latest)
        _switch(root, key, active)
        return f"已更新到 {latest}，新任务将使用此版本"


if __name__ == "__main__":
    try:
        action, = sys.argv[1:]
        if action not in ("update", "rollback"):
            raise ValueError("未知操作")
        print(change_version(Path(os.environ[ROOT_ENV]), action == "rollback"))
    except Timeout:
        sys.exit("已有更新操作正在进行")
    except Exception as exc:
        sys.exit(f"视频提取器操作失败：{exc}")
