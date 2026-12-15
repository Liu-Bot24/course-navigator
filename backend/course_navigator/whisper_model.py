"""Verified, resumable storage for the multilingual whisper.cpp base model."""
from __future__ import annotations

import asyncio
import hashlib
import os
import sys
from collections.abc import Callable
from pathlib import Path

import httpx
from filelock import FileLock, Timeout

MODEL_NAME = "ggml-base.bin"
MODEL_URL = f"https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{MODEL_NAME}"
MODEL_SIZE = 147_951_465
MODEL_SHA256 = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"

Progress = Callable[[int, str], None]
CheckCancelled = Callable[[], None]


class ModelError(RuntimeError):
    pass


def model_directory() -> Path:
    configured = os.getenv("COURSE_NAVIGATOR_MODEL_DIR", "").strip()
    if configured:
        return Path(configured).expanduser()
    if sys.platform == "win32":
        root = Path(os.getenv("APPDATA") or Path.home() / "AppData" / "Roaming")
    elif sys.platform == "darwin":
        root = Path.home() / "Library" / "Application Support"
    else:
        root = Path(os.getenv("XDG_DATA_HOME") or Path.home() / ".local" / "share")
    return root / "Course Navigator" / "models"


def _verified(path: Path, check: CheckCancelled) -> bool:
    if not path.is_file() or path.stat().st_size != MODEL_SIZE:
        return False
    digest = hashlib.sha256()
    with path.open("rb") as source:
        while block := source.read(1024 * 1024):
            check()
            digest.update(block)
    return digest.hexdigest() == MODEL_SHA256


async def _download(part: Path, progress: Progress, check: CheckCancelled) -> None:
    offset = part.stat().st_size if part.exists() else 0
    headers = {"Accept-Encoding": "identity"}
    if offset:
        headers["Range"] = f"bytes={offset}-"
    url = os.getenv("COURSE_NAVIGATOR_WHISPER_MODEL_URL", "").strip() or MODEL_URL
    async with httpx.AsyncClient(follow_redirects=True, timeout=30) as client:
        async with client.stream("GET", url, headers=headers) as response:
            if response.status_code == 200:
                offset = 0  # A mirror may ignore Range. Never append a full response.
            elif response.status_code == 206:
                expected = f"bytes {offset}-{MODEL_SIZE - 1}/{MODEL_SIZE}"
                if response.headers.get("Content-Range") != expected:
                    raise ModelError("本地 ASR 模型下载范围不匹配")
            else:
                raise ModelError(f"本地 ASR 模型下载失败 (HTTP {response.status_code})")
            last = -1
            with part.open("ab" if offset else "wb") as out:
                async for block in response.aiter_bytes(128 * 1024):
                    check()
                    offset += len(block)
                    if offset > MODEL_SIZE:
                        raise ModelError("本地 ASR 模型大小不匹配")
                    out.write(block)
                    percent = offset * 100 // MODEL_SIZE
                    if percent != last:
                        progress(33 + percent * 20 // 100, f"正在下载本地 ASR 模型 {percent}%")
                        last = percent
    if offset != MODEL_SIZE:
        raise ModelError("本地 ASR 模型下载中断，重试可继续下载")


async def _cancellable_download(part: Path, progress: Progress, check: CheckCancelled) -> None:
    # Poll independently of the socket so a stalled connection is cancellable too.
    task = asyncio.create_task(_download(part, progress, check))
    try:
        while not task.done():
            check()
            await asyncio.wait({task}, timeout=0.15)
        await task
    finally:
        if not task.done():
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)


def ensure_model(progress: Progress, check: CheckCancelled) -> Path:
    check()
    root = model_directory()
    root.mkdir(parents=True, exist_ok=True)
    model = root / MODEL_NAME
    part = root / (MODEL_NAME + ".part")
    lock = FileLock(root / (MODEL_NAME + ".lock"))
    while True:
        check()
        try:
            lock.acquire(timeout=0.2)
            break
        except Timeout:
            progress(32, "正在等待本地 ASR 模型")
    try:
        if _verified(model, check):
            return model
        if part.exists() and part.stat().st_size >= MODEL_SIZE:
            if _verified(part, check):
                part.replace(model)
                return model
            part.unlink()
        # A partial file might have come from a broken mirror. Retry once
        # without the prefix if the resumed file doesn't pass verification.
        resumed = part.exists() and part.stat().st_size > 0
        while True:
            check()
            progress(33, "正在连接本地 ASR 模型下载站")
            try:
                asyncio.run(_cancellable_download(part, progress, check))
            except httpx.HTTPError as exc:
                raise ModelError("本地 ASR 模型下载失败，请检查网络后重试") from exc
            progress(54, "正在校验本地 ASR 模型")
            if _verified(part, check):
                check()
                part.replace(model)
                return model
            part.unlink(missing_ok=True)
            if not resumed:
                raise ModelError("本地 ASR 模型 SHA-256 校验失败")
            resumed = False
    finally:
        lock.release()
