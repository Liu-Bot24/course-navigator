import asyncio
import hashlib
import subprocess
import sys
import time

import httpx
import pytest

from course_navigator import whisper_model as models
from course_navigator import ytdlp


@pytest.fixture
def model(monkeypatch, tmp_path):
    data = b"x" * (128 * 1024) + b"verified"
    monkeypatch.setenv("COURSE_NAVIGATOR_MODEL_DIR", str(tmp_path / "models"))
    monkeypatch.setenv("COURSE_NAVIGATOR_WHISPER_MODEL_URL", "https://mirror.invalid/base")
    monkeypatch.setattr(models, "MODEL_SIZE", len(data))
    monkeypatch.setattr(models, "MODEL_SHA256", hashlib.sha256(data).hexdigest())
    path = models.model_directory() / models.MODEL_NAME
    path.parent.mkdir()
    return data, path, path.with_suffix(".bin.part")


def transport(monkeypatch, handler):
    client = httpx.AsyncClient
    monkeypatch.setattr(httpx, "AsyncClient", lambda **kw: client(transport=httpx.MockTransport(handler), **kw))


def noop(*args):
    pass


@pytest.mark.parametrize("honors_range", [True, False])
def test_cancel_then_resume_or_restart_without_duplicating_prefix(monkeypatch, model, honors_range):
    data, path, part = model
    requests = []

    def handler(request):
        assert str(request.url) == "https://mirror.invalid/base"
        requests.append(request.headers.get("Range"))
        if honors_range and requests[-1]:
            return httpx.Response(206, content=data[-8:], headers={
                "Content-Range": f"bytes {len(data)-8}-{len(data)-1}/{len(data)}",
            })
        return httpx.Response(200, content=data)

    def cancel_on_progress(value, message):
        if "%" in message:
            raise ytdlp.YtDlpCancelled()

    transport(monkeypatch, handler)
    with pytest.raises(ytdlp.YtDlpCancelled):
        models.ensure_model(cancel_on_progress, noop)
    assert not path.exists() and part.read_bytes() == data[:-8]
    assert models.ensure_model(noop, noop).read_bytes() == data
    assert not part.exists()
    assert models.ensure_model(noop, noop) == path
    assert requests == [None, f"bytes={len(data)-8}-"]


def test_cancel_while_waiting_for_headers(monkeypatch, model):
    started = False

    async def stall(_request):
        nonlocal started
        started = True
        await asyncio.sleep(5)
        pytest.fail("download was not cancelled")

    def check():
        if started:
            raise ytdlp.YtDlpCancelled()

    transport(monkeypatch, stall)
    with pytest.raises(ytdlp.YtDlpCancelled):
        models.ensure_model(noop, check)
    assert not model[1].exists()


def test_reject_invalid_range_and_preserve_partial_file(monkeypatch, model):
    data, path, part = model
    part.write_bytes(data[:10])
    transport(monkeypatch, lambda _: httpx.Response(206, content=data))
    with pytest.raises(models.ModelError, match="范围"):
        models.ensure_model(noop, noop)
    assert not path.exists() and part.read_bytes() == data[:10]


def test_corrupt_download_is_not_published(monkeypatch, model):
    data, path, part = model
    transport(monkeypatch, lambda _: httpx.Response(200, content=b"!" * len(data)))
    with pytest.raises(models.ModelError, match="SHA-256"):
        models.ensure_model(noop, noop)
    assert not path.exists() and not part.exists()


def test_repair_bad_cache_and_stale_partial(monkeypatch, model):
    data, path, part = model
    path.write_bytes(b"!" * len(data))
    part.write_bytes(b"!")
    requests = []

    def handler(request):
        requests.append(request.headers.get("Range"))
        if requests[-1]:
            return httpx.Response(206, content=data[1:], headers={
                "Content-Range": f"bytes 1-{len(data)-1}/{len(data)}",
            })
        return httpx.Response(200, content=data)

    transport(monkeypatch, handler)
    assert models.ensure_model(noop, noop).read_bytes() == data
    assert requests == ["bytes=1-", None]


def test_model_location_is_independent_of_runtime(monkeypatch, tmp_path):
    monkeypatch.delenv("COURSE_NAVIGATOR_MODEL_DIR", raising=False)
    monkeypatch.setenv("APPDATA", str(tmp_path))
    monkeypatch.setattr(sys, "platform", "win32")
    assert models.model_directory() == tmp_path / "Course Navigator" / "models"


@pytest.mark.parametrize("variant", ["portable", "avx2"])
def test_worker_selection(monkeypatch, tmp_path, variant):
    worker = tmp_path / "asr-worker.exe"
    avx = tmp_path / "asr-worker-avx2.exe"
    avx.touch()
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(ytdlp, "run_hidden", lambda *a, **kw: subprocess.CompletedProcess([], 0, variant))
    assert ytdlp._select_worker(worker) == (avx if variant == "avx2" else worker)


def test_explicit_legacy_binary_wins(monkeypatch, tmp_path):
    legacy = tmp_path / "legacy"
    legacy.touch()
    monkeypatch.setenv("COURSE_NAVIGATOR_WHISPER_BINARY", str(legacy))
    monkeypatch.setattr(ytdlp, "resolve_tool", lambda _: pytest.fail("unexpected worker lookup"))
    calls = []

    class Legacy:
        returncode = 0

        def communicate(self, timeout):
            (tmp_path / "legacy.vtt").write_text("WEBVTT\n\n00:00.000 --> 00:01.000\n舊版\n", encoding="utf8")
            return "", ""

    monkeypatch.setattr(ytdlp, "popen_hidden", lambda cmd, **kw: calls.append(cmd) or Legacy())
    result = ytdlp._run_whisper_asr(tmp_path / "audio.wav", tmp_path, "zh-TW")
    assert result[0].text == "旧版"
    assert calls[0][0] == str(legacy)
    assert calls[0][-2:] == ["--language", "Chinese"]


@pytest.mark.parametrize("mode", ["success", "cancel", "bad_decode", "crash"])
def test_pipeline_reaps_children_and_only_publishes_success(monkeypatch, tmp_path, mode):
    monkeypatch.delenv("COURSE_NAVIGATOR_WHISPER_BINARY", raising=False)
    monkeypatch.setattr(ytdlp, "resolve_tool", lambda tool: tmp_path / tool)
    monkeypatch.setattr(ytdlp, "ensure_model", lambda *_: tmp_path / "model")
    spawn = ytdlp.popen_hidden
    processes = []
    messages = []

    def start(cmd, **kwargs):
        if cmd[0].endswith("ffmpeg"):
            assert cmd[-8:] == [
                "-vn", "-ar", "16000", "-ac", "1", "-f", "s16le", "pipe:1",
            ]
            script = "import sys; sys.stdout.buffer.write(b'pcm')"
            if mode == "bad_decode":
                script += "; sys.exit(1)"
            if mode == "cancel":
                script += "; import time; time.sleep(15)"
        else:
            assert cmd[2] == "Chinese"
            script = (
                "import sys, time, pathlib; "
                "print('{\"progress\":42}', flush=True); "
                f"pathlib.Path({cmd[3]!r}).write_text('WEBVTT\\n\\n00:00.000 --> 00:01.000\\n測試\\n',encoding='utf8'); "
            )
            if mode == "cancel":
                script += "time.sleep(15)"
            else:
                script += "assert sys.stdin.buffer.read()==b'pcm'"
                if mode == "crash":
                    script += "; sys.exit(1)"
        child = spawn([sys.executable, "-c", script], **kwargs)
        processes.append(child)
        return child

    monkeypatch.setattr(ytdlp, "popen_hidden", start)

    def run():
        return ytdlp.YtDlpRunner().extract_asr_from_file(
            tmp_path / "video.mp4", tmp_path, "abc", "zh-Hant",
            lambda value, message: messages.append(message),
            should_cancel=lambda: mode == "cancel" and any("42%" in msg for msg in messages),
        )

    if mode == "success":
        assert run()[0].text == "测试"
        assert (tmp_path / "transcript.vtt").exists()
    else:
        start_time = time.monotonic()
        with pytest.raises(ytdlp.YtDlpCancelled if mode == "cancel" else ytdlp.YtDlpError):
            run()
        assert not list(tmp_path.rglob("*.vtt"))
        assert time.monotonic() - start_time < 10
    assert any("42%" in msg for msg in messages)
    assert len(processes) == 2 and all(p.poll() is not None for p in processes)
    assert not list(tmp_path.rglob("*.wav"))


def test_native_audio_formats_are_discovered_and_counted_in_cache(tmp_path):
    from course_navigator.app import _iter_asr_cache_files

    root = tmp_path / "subtitles" / "lesson"
    root.mkdir(parents=True)
    audio = set()
    for ext in ("aiff", "alac", "flac", "m4a", "mka", "mp3", "ogg", "opus", "wav", "wma", "webm"):
        path = root / f"{ext}.{ext}"
        path.touch()
        audio.add(path)
        assert ytdlp._find_newest_audio(root, ext) == path
    for ext in ("vtt", "mp4", "part", "bin"):
        (root / f"lesson.{ext}").touch()
    assert ytdlp._find_newest_audio(root, "lesson") is None
    assert set(_iter_asr_cache_files(tmp_path)) == audio
