import json
import subprocess
import sys
from pathlib import Path
from threading import Event

import pytest
import course_navigator.ytdlp as ytdlp_module

from course_navigator.config import OnlineAsrServiceConfig, OnlineAsrSettings
from course_navigator.models import DownloadRequest, ExtractRequest, VideoMetadata
from course_navigator.online_asr import (
    _audio_chunks,
    _audio_duration,
    _compress_audio,
    _extract_audio,
    _segments_from_payload,
    _transcribe_chunk,
    extract_online_asr_transcript,
)
from course_navigator.ytdlp import (
    YtDlpCancelled,
    YtDlpError,
    YtDlpRunner,
    _extract_audio_file,
    _run_whisper_asr,
    build_auth_args,
    build_runtime_args,
    choose_source_subtitle_language,
)


def _fake_executable(path: Path) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("", encoding="utf-8")
    path.chmod(0o755)
    return path


def test_build_auth_args_for_normal_mode():
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="normal")

    assert build_auth_args(request) == []


def test_build_auth_args_for_browser_cookie_mode():
    request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc",
        mode="browser",
        browser="chrome",
    )

    assert build_auth_args(request) == ["--cookies-from-browser", "chrome"]


def test_build_auth_args_for_browser_cookie_mode_can_dump_to_cache(tmp_path):
    cookies_path = tmp_path / "chrome.cookies.txt"
    request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc",
        mode="browser",
        browser="chrome",
        cookies_path=str(cookies_path),
    )

    assert build_auth_args(request) == ["--cookies", str(cookies_path), "--cookies-from-browser", "chrome"]


def test_build_auth_args_defaults_blank_browser_to_chrome():
    request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc",
        mode="browser",
        browser="  ",
    )

    assert build_auth_args(request) == ["--cookies-from-browser", "chrome"]


def test_build_auth_args_for_cookie_file_mode():
    request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc",
        mode="cookies",
        cookies_path="/tmp/cookies.txt",
    )

    assert build_auth_args(request) == ["--cookies", str(Path("/tmp/cookies.txt").expanduser())]


def test_build_auth_args_expands_cookie_file_home():
    request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc",
        mode="cookies",
        cookies_path="~/cookies.txt",
    )

    assert Path(build_auth_args(request)[1]).name == "cookies.txt"
    assert "~" not in build_auth_args(request)[1]


def test_cookie_file_mode_requires_path():
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="cookies")

    with pytest.raises(ValueError, match="cookies_path"):
        build_auth_args(request)


@pytest.mark.parametrize(("override", "name", "program"), [("", "quickjs", "qjs"), ("node", "node", "node"), ("deno", "deno", "deno")])
def test_runtime_args_for_youtube_challenge_solver(monkeypatch, tmp_path, override, name, program):
    monkeypatch.setenv("COURSE_NAVIGATOR_JS_RUNTIME", override)
    runtime_dir = tmp_path / "runtime-tools" / "node"
    executable_name = program + (".exe" if sys.platform == "win32" else "")
    executable = _fake_executable(runtime_dir / executable_name)
    monkeypatch.setenv("PATH", str(tmp_path / "empty-path"))
    monkeypatch.setenv("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", str(runtime_dir))

    args = build_runtime_args()

    assert "--js-runtimes" in args
    js_runtime = args[args.index("--js-runtimes") + 1]
    assert js_runtime.startswith(name + ":")
    assert Path(js_runtime.removeprefix(name + ":")).samefile(executable)
    assert "--remote-components" not in args
    assert "--no-js-runtimes" in args
    assert "--no-playlist" in args


def test_default_ytdlp_runner_uses_standalone_binary(monkeypatch):
    calls = []

    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Lesson",
                "webpage_url": "https://example.com/watch",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)

    YtDlpRunner().fetch_metadata(ExtractRequest(url="https://www.youtube.com/watch?v=abc"))

    assert Path(calls[0][0]).stem == "yt-dlp"


@pytest.mark.parametrize("source", [
    "https://www.youtube.com/watch?v=-abc", "https://media.example/课程?v=1&part=2", "lesson-42",
])
def test_downloader_commands_end_options_before_the_source(monkeypatch, tmp_path, source):
    calls = []

    class Result:
        returncode = 0
        stdout = json.dumps({"id": "abc123", "title": "A Lesson", "extractor": "youtube"})
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    request = ExtractRequest(url=source)

    YtDlpRunner().fetch_metadata(request)
    with pytest.raises(YtDlpError):
        YtDlpRunner().extract_subtitles(request, tmp_path / "subs")
    with pytest.raises(YtDlpError, match="audio file"):
        YtDlpRunner().extract_asr(request, tmp_path / "audio", "lesson")
    with pytest.raises(YtDlpError, match="audio file"):
        _extract_audio(request, tmp_path, "lesson", None)

    class FinishedDownload:
        stdout = ()

        def wait(self):
            return 0

    def fake_download(cmd, **_kwargs):
        calls.append(cmd)
        return FinishedDownload()

    monkeypatch.setattr(ytdlp_module, "popen_hidden", fake_download)
    # The process exits without creating a video, just as the audio stubs do.
    with pytest.raises(YtDlpError, match="video"):
        YtDlpRunner().download_video(DownloadRequest(url=source), tmp_path / "video", "lesson")

    assert len(calls) == 5
    assert all(cmd[-2:] == ["--", source] and cmd.count("--") == 1 for cmd in calls)


def test_metadata_and_subtitle_queries_fail_instead_of_hanging(monkeypatch, tmp_path):
    timeouts = []

    def fake_run(cmd, capture_output, text, check, timeout=None, **_kwargs):
        timeouts.append(timeout)
        raise subprocess.TimeoutExpired(cmd, timeout)

    monkeypatch.setattr("subprocess.run", fake_run)
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc")

    with pytest.raises(YtDlpError, match="180 秒内没有响应"):
        YtDlpRunner().fetch_metadata(request)
    with pytest.raises(YtDlpError, match="180 秒内没有响应"):
        YtDlpRunner().extract_subtitles(request, tmp_path / "subs")

    assert timeouts == [ytdlp_module.YTDLP_QUERY_TIMEOUT_SECONDS] * 2

    # Audio extraction is a download, so only cancellation may stop it.
    timeouts.clear()

    def failing_download(cmd, capture_output, text, check, timeout=None, **_kwargs):
        timeouts.append(timeout)
        return subprocess.CompletedProcess(cmd, 1, "", "network error")

    monkeypatch.setattr("subprocess.run", failing_download)
    with pytest.raises(YtDlpError):
        YtDlpRunner().extract_asr(request, tmp_path / "asr", "abc")
    assert timeouts == [None]


def test_media_duration_is_unknown_when_ffprobe_hangs(monkeypatch, tmp_path):
    timeouts = []

    def fake_run(cmd, capture_output, text, check, timeout=None, **_kwargs):
        timeouts.append(timeout)
        raise subprocess.TimeoutExpired(cmd, timeout)

    monkeypatch.setattr("subprocess.run", fake_run)

    assert YtDlpRunner().probe_local_video_duration(tmp_path / "lesson.mp4") is None
    assert timeouts == [ytdlp_module.FFPROBE_TIMEOUT_SECONDS]


def test_fetch_metadata_parses_ytdlp_json(monkeypatch):
    calls = []

    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Lesson",
                "duration": 125,
                "uploader": "Lesson Uploader",
                "channel": "Lesson Channel",
                "creator": "Lesson Creator",
                "description": "Lesson summary with trusted course terms.",
                "playlist_title": "A Course",
                "playlist_index": 3,
                "webpage_url": "https://example.com/watch",
                "extractor": "youtube",
                "url": "https://cdn.example.com/video.m3u8",
                "language": "en",
                "subtitles": {"en": [{"ext": "vtt"}]},
                "automatic_captions": {"zh-Hans": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser")

    metadata = runner.fetch_metadata(request)

    assert calls[0][:5] == [
        "yt-dlp",
        "--skip-download",
        "--dump-json",
        "--no-warnings",
        "--ignore-no-formats-error",
    ]
    assert "--write-subs" in calls[0]
    assert "--write-auto-subs" in calls[0]
    assert calls[0][calls[0].index("--sub-langs") + 1] == "all"
    assert "--cookies-from-browser" in calls[0]
    assert metadata.id == "abc123"
    assert metadata.title == "A Lesson"
    assert metadata.uploader == "Lesson Uploader"
    assert metadata.channel == "Lesson Channel"
    assert metadata.creator == "Lesson Creator"
    assert metadata.description == "Lesson summary with trusted course terms."
    assert metadata.playlist_title == "A Course"
    assert metadata.playlist_index == 3
    assert metadata.language == "en"
    assert metadata.stream_url == "https://cdn.example.com/video.m3u8"
    assert metadata.subtitles == ["en"]
    assert metadata.automatic_captions == ["zh-Hans"]


def test_fetch_metadata_uses_single_file_fallback_format(monkeypatch):
    calls = []

    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)

    YtDlpRunner(binary="yt-dlp").fetch_metadata(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")
    )

    assert "--format" in calls[0]
    assert "--ignore-no-formats-error" in calls[0]
    assert calls[0][calls[0].index("--format") + 1] == "best/bestvideo*+bestaudio/best"
    assert calls[0].index("--format") < calls[0].index("--write-subs")


def test_ytdlp_commands_enable_youtube_challenge_solver_and_single_video_mode(monkeypatch, tmp_path):
    run_calls = []
    popen_calls = []

    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {"en": [{"ext": "vtt"}]},
                "automatic_captions": {},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        run_calls.append(cmd)
        if "--write-subs" in cmd and "--dump-json" not in cmd:
            Path(tmp_path, "abc.en.vtt").write_text(
                "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n",
                encoding="utf-8",
            )
        if "--extract-audio" in cmd:
            Path(tmp_path, "abc.wav").write_text("audio", encoding="utf-8")
        return Result()

    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            popen_calls.append(cmd)
            self.stdout = iter([])

        def wait(self):
            Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

        def communicate(self, timeout=None):
            Path(tmp_path, "abc.vtt").write_text(
                "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n",
                encoding="utf-8",
            )
            return "", ""

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/whisper" if name == "whisper" else None)
    runner = YtDlpRunner(binary="yt-dlp")
    extract_request = ExtractRequest(
        url="https://www.youtube.com/watch?v=abc&list=PL123",
        mode="browser",
        browser="chrome",
        language="en",
    )
    download_request = DownloadRequest(
        url="https://www.youtube.com/watch?v=abc&list=PL123",
        mode="browser",
        browser="chrome",
    )

    runner.fetch_metadata(extract_request)
    runner.extract_subtitles(extract_request, tmp_path, make_metadata(language="en", subtitles=["en"], automatic_captions=[]))
    runner.download_video(download_request, tmp_path, "abc")
    runner.extract_asr(extract_request, tmp_path, "abc")

    yt_dlp_commands = [cmd for cmd in [*run_calls, *popen_calls] if cmd[0] == "yt-dlp"]
    assert len(yt_dlp_commands) == 4
    for cmd in yt_dlp_commands:
        assert "--js-runtimes" in cmd
        assert cmd[cmd.index("--js-runtimes") + 1].startswith("quickjs")
        assert "--remote-components" not in cmd
        assert "--no-playlist" in cmd


def test_fetch_metadata_keeps_bilibili_subtitles_visible(monkeypatch):
    calls = []

    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "BV1iVoVBgERD",
                "title": "A Bili Lesson",
                "duration": 12818,
                "webpage_url": "https://www.bilibili.com/video/BV1iVoVBgERD/",
                "extractor": "BiliBili",
                "language": "zh",
                "subtitles": {"danmaku": [{"ext": "xml"}], "ai-zh": [{"ext": "srt"}]},
                "automatic_captions": {},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.bilibili.com/video/BV1iVoVBgERD/", mode="browser")

    metadata = runner.fetch_metadata(request)

    assert "--write-subs" in calls[0]
    assert metadata.subtitles == ["ai-zh", "danmaku"]


def test_choose_source_subtitle_language_prefers_metadata_language():
    metadata = make_metadata(language="ja", subtitles=["en", "ja"], automatic_captions=["zh-Hans"])

    assert choose_source_subtitle_language(metadata) == "ja"


def test_choose_source_subtitle_language_matches_language_family():
    metadata = make_metadata(language="zh", subtitles=["en", "zh-Hans"], automatic_captions=[])

    assert choose_source_subtitle_language(metadata) == "zh-Hans"


def test_choose_source_subtitle_language_skips_danmaku():
    metadata = make_metadata(language="zh", subtitles=["danmaku", "ai-zh"], automatic_captions=[])

    assert choose_source_subtitle_language(metadata) == "ai-zh"


def test_choose_source_subtitle_language_prefers_chinese_for_bilibili_without_metadata_language():
    metadata = make_metadata(
        language=None,
        subtitles=["ai-ar", "ai-en", "ai-es", "ai-ja", "ai-pt", "ai-zh", "danmaku"],
        automatic_captions=[],
        title="【示例作者】这节课解释视觉现象",
        extractor="BiliBili",
    )

    assert choose_source_subtitle_language(metadata) == "ai-zh"


def test_choose_source_subtitle_language_retries_all_when_only_danmaku_is_visible():
    metadata = make_metadata(language="zh", subtitles=["danmaku"], automatic_captions=[])

    assert choose_source_subtitle_language(metadata) == "all,-danmaku,-live_chat,-comments,-rechat"


def test_choose_source_subtitle_language_keeps_explicit_override():
    metadata = make_metadata(language="en", subtitles=["en"], automatic_captions=["zh-Hans"])

    assert choose_source_subtitle_language(metadata, requested="zh-Hans") == "zh-Hans"


def test_fetch_metadata_does_not_use_video_only_split_stream(monkeypatch):
    class Result:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "BV1iVoVBgERD",
                "title": "A Bili Lesson",
                "duration": 12818,
                "webpage_url": "https://www.bilibili.com/video/BV1iVoVBgERD/",
                "extractor": "BiliBili",
                "requested_formats": [
                    {"url": "https://cdn.example.com/video.m4s", "vcodec": "av01", "acodec": "none"},
                    {"url": "https://cdn.example.com/audio.m4s", "vcodec": "none", "acodec": "mp4a.40.2"},
                ],
                "formats": [
                    {"url": "https://cdn.example.com/video.m4s", "vcodec": "av01", "acodec": "none"},
                    {"url": "https://cdn.example.com/audio.m4s", "vcodec": "none", "acodec": "mp4a.40.2"},
                ],
                "subtitles": {"ai-zh": [{"ext": "srt"}]},
                "automatic_captions": {},
            }
        )
        stderr = ""

    monkeypatch.setattr("subprocess.run", lambda *args, **kwargs: Result())
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.bilibili.com/video/BV1iVoVBgERD/", mode="browser")

    metadata = runner.fetch_metadata(request)

    assert metadata.stream_url is None


def test_fetch_metadata_raises_useful_error(monkeypatch):
    class Result:
        returncode = 1
        stdout = ""
        stderr = "Sign in to confirm you are not a bot"

    monkeypatch.setattr("subprocess.run", lambda *args, **kwargs: Result())
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc")

    with pytest.raises(YtDlpError, match="Sign in"):
        runner.fetch_metadata(request)


def test_fetch_metadata_retries_without_browser_cookies_when_cookie_database_is_locked(monkeypatch):
    calls = []

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271"

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Public Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedCookieResult() if len(calls) == 1 else MetadataResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    metadata = runner.fetch_metadata(request)

    assert metadata.id == "abc123"
    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]


def test_fetch_metadata_retries_without_browser_cookies_when_dpapi_decryption_fails(monkeypatch):
    calls = []

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Failed to decrypt with DPAPI. See https://github.com/yt-dlp/yt-dlp/issues/10927"

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Public Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedCookieResult() if len(calls) == 1 else MetadataResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    metadata = runner.fetch_metadata(request)

    assert metadata.id == "abc123"
    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]


def test_fetch_metadata_saves_browser_cookie_cache_when_configured(monkeypatch, tmp_path):
    calls = []

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Cookie Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return MetadataResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp", cookie_cache_dir=tmp_path)

    metadata = runner.fetch_metadata(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")
    )

    cache_file = tmp_path / "chrome.cookies.txt"
    assert metadata.id == "abc123"
    assert cache_file.exists()
    assert "--cookies" in calls[0]
    assert calls[0][calls[0].index("--cookies") + 1] == str(cache_file)
    assert calls[0][calls[0].index("--cookies-from-browser") + 1] == "chrome"


def test_fetch_metadata_snapshots_windows_chrome_cookies_before_ytdlp(monkeypatch, tmp_path):
    user_data = tmp_path / "Google" / "Chrome" / "User Data"
    network_dir = user_data / "Default" / "Network"
    network_dir.mkdir(parents=True)
    (user_data / "Local State").write_text("{}", encoding="utf-8")
    (network_dir / "Cookies").write_text("sqlite", encoding="utf-8")
    copied_sources: list[Path] = []
    browser_sources: list[str] = []
    snapshot_paths: list[Path] = []

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Cookie Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    real_copy2 = ytdlp_module.shutil.copy2

    def fake_copy2(src, dst, *args, **kwargs):
        copied_sources.append(Path(src))
        return real_copy2(src, dst, *args, **kwargs)

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        browser_source = cmd[cmd.index("--cookies-from-browser") + 1]
        browser_sources.append(browser_source)
        assert browser_source.startswith("chrome:")
        snapshot_profile = Path(browser_source.split(":", 1)[1])
        snapshot_paths.append(snapshot_profile)
        assert (snapshot_profile.parent / "Local State").exists()
        assert (snapshot_profile / "Network" / "Cookies").exists()
        return MetadataResult()

    monkeypatch.setattr(ytdlp_module.sys, "platform", "win32")
    monkeypatch.setattr(ytdlp_module, "build_runtime_args", lambda: ["--no-playlist"])
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path))
    monkeypatch.setattr(ytdlp_module.shutil, "copy2", fake_copy2)
    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")

    metadata = runner.fetch_metadata(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")
    )

    assert metadata.id == "abc123"
    assert user_data / "Local State" in copied_sources
    assert network_dir / "Cookies" in copied_sources
    assert browser_sources and browser_sources[0] != "chrome"
    assert snapshot_paths and not snapshot_paths[0].exists()


def test_fetch_metadata_leaves_windows_firefox_cookies_to_ytdlp(monkeypatch):
    browser_sources: list[str] = []

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Firefox Cookie Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        browser_sources.append(cmd[cmd.index("--cookies-from-browser") + 1])
        return MetadataResult()

    monkeypatch.setattr(ytdlp_module.sys, "platform", "win32")
    monkeypatch.setattr(ytdlp_module, "build_runtime_args", lambda: ["--no-playlist"])
    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")

    metadata = runner.fetch_metadata(
        ExtractRequest(
            url="https://www.youtube.com/watch?v=abc",
            mode="browser",
            browser="firefox:abc.default-release::Work",
        )
    )

    assert metadata.id == "abc123"
    assert browser_sources == ["firefox:abc.default-release::Work"]


def test_fetch_metadata_uses_cached_browser_cookies_when_browser_database_is_locked(monkeypatch, tmp_path):
    calls = []
    cache_file = tmp_path / "chrome.cookies.txt"
    cache_file.write_text(
        "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tcached\n",
        encoding="utf-8",
    )

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Could not copy Chrome cookie database"

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "Cached Cookie Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedCookieResult() if len(calls) == 1 else MetadataResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp", cookie_cache_dir=tmp_path)

    metadata = runner.fetch_metadata(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")
    )

    assert metadata.id == "abc123"
    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]
    assert calls[1][calls[1].index("--cookies") + 1] == str(cache_file)


def test_fetch_metadata_preserves_cookie_copy_error_when_normal_retry_still_requires_login(monkeypatch):
    calls = []

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271"

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedCookieResult() if len(calls) == 1 else FailedLoginResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    with pytest.raises(YtDlpError, match="浏览器正在运行或 Cookie 数据库被锁定"):
        runner.fetch_metadata(request)

    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]


def test_fetch_metadata_preserves_dpapi_error_when_normal_retry_still_requires_login(monkeypatch):
    calls = []

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Failed to decrypt with DPAPI. See https://github.com/yt-dlp/yt-dlp/issues/10927"

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedCookieResult() if len(calls) == 1 else FailedLoginResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    with pytest.raises(YtDlpError, match="DPAPI/App-Bound"):
        runner.fetch_metadata(request)

    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]


def test_fetch_metadata_retries_plain_browser_with_detected_profile_when_login_required(monkeypatch):
    calls = []

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    class MetadataResult:
        returncode = 0
        stdout = json.dumps(
            {
                "id": "abc123",
                "title": "A Profile Lesson",
                "webpage_url": "https://www.youtube.com/watch?v=abc",
                "extractor": "youtube",
                "subtitles": {},
                "automatic_captions": {"en": [{"ext": "vtt"}]},
            }
        )
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedLoginResult() if len(calls) == 1 else MetadataResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr(ytdlp_module, "_browser_cookie_profile_sources", lambda browser: [f"{browser}:Default"])
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    metadata = runner.fetch_metadata(request)

    assert metadata.id == "abc123"
    assert calls[0][calls[0].index("--cookies-from-browser") + 1] == "chrome"
    assert calls[1][calls[1].index("--cookies-from-browser") + 1] == "chrome:Default"


def test_fetch_metadata_reports_cookie_database_error_from_profile_retry(monkeypatch):
    calls = []

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    class FailedCookieResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: Could not copy Chrome cookie database"

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        if len(calls) == 1:
            return FailedLoginResult()
        if len(calls) == 2:
            return FailedCookieResult()
        return FailedLoginResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr(ytdlp_module, "_browser_cookie_profile_sources", lambda browser: [f"{browser}:Default"])
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    with pytest.raises(YtDlpError, match="无法读取浏览器 Cookie 来源 chrome:Default"):
        runner.fetch_metadata(request)

    assert len(calls) == 3


def test_fetch_metadata_does_not_retry_explicit_browser_profile(monkeypatch):
    calls = []

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        return FailedLoginResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr(ytdlp_module, "_browser_cookie_profile_sources", lambda browser: [f"{browser}:Default"])
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome:Default")

    with pytest.raises(YtDlpError, match="Sign in"):
        runner.fetch_metadata(request)

    assert len(calls) == 1


def test_extract_subtitles_reads_generated_vtt(monkeypatch, tmp_path):
    calls = []

    class Result:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        Path(tmp_path, "abc.en.vtt").write_text(
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n",
            encoding="utf-8",
        )
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc", language="en")

    segments = runner.extract_subtitles(request, tmp_path)

    assert "--ignore-no-formats-error" in calls[0]
    assert segments[0].text == "Hi"
    assert segments[0].start == 1.0


def test_extract_subtitles_uses_auto_source_language(monkeypatch, tmp_path):
    calls = []

    class Result:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        Path(tmp_path, "abc.ja.vtt").write_text(
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nこんにちは\n",
            encoding="utf-8",
        )
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.youtube.com/watch?v=abc")
    metadata = make_metadata(language="ja", subtitles=["en", "ja"], automatic_captions=[])

    segments = runner.extract_subtitles(request, tmp_path, metadata)

    assert calls[0][calls[0].index("--sub-langs") + 1] == "ja"
    assert segments[0].text == "こんにちは"


def test_extract_subtitles_clears_stale_subtitle_files(monkeypatch, tmp_path):
    Path(tmp_path, "abc.ai-ar.vtt").write_text(
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nمرحبا\n",
        encoding="utf-8",
    )

    class Result:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        Path(tmp_path, "abc.ai-zh.vtt").write_text(
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n你好\n",
            encoding="utf-8",
        )
        return Result()

    monkeypatch.setattr("subprocess.run", fake_run)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://www.bilibili.com/video/BVabc/")
    metadata = make_metadata(
        language=None,
        subtitles=["ai-ar", "ai-zh", "danmaku"],
        automatic_captions=[],
        title="中文视频",
        extractor="BiliBili",
    )

    segments = runner.extract_subtitles(request, tmp_path, metadata)

    assert segments[0].text == "你好"
    assert not Path(tmp_path, "abc.ai-ar.vtt").exists()


def test_extract_subtitles_falls_back_to_hls_manifest_tracks(monkeypatch, tmp_path):
    class Result:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_download_text(url: str) -> str:
        if url == "https://cdn.example.com/master.m3u8":
            return (
                "#EXTM3U\n"
                '#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="subs",NAME="English",LANGUAGE="en-Us",'
                'URI="subs/en.m3u8"\n'
            )
        if url == "https://cdn.example.com/subs/en.m3u8":
            return "#EXTM3U\n#EXTINF:10.0,\nlesson.vtt\n#EXT-X-ENDLIST\n"
        if url == "https://cdn.example.com/subs/lesson.vtt":
            return "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nHello from HLS\n"
        raise AssertionError(f"unexpected URL {url}")

    monkeypatch.setattr("subprocess.run", lambda *args, **kwargs: Result())
    monkeypatch.setattr(ytdlp_module, "_download_text", fake_download_text)
    runner = YtDlpRunner(binary="yt-dlp")
    request = ExtractRequest(url="https://example.com/lesson")
    metadata = make_metadata(language="en", subtitles=[], automatic_captions=[])
    metadata.hls_manifest_url = "https://cdn.example.com/master.m3u8"

    segments = runner.extract_subtitles(request, tmp_path, metadata)

    assert segments[0].text == "Hello from HLS"
    assert segments[0].start == 1.0
    assert list(tmp_path.glob("*.hls.vtt"))


def test_download_video_returns_generated_video(monkeypatch, tmp_path):
    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.cmd = cmd
            self.stdout = iter([])

        def wait(self):
            Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc")

    path = runner.download_video(request, tmp_path, "abc")

    assert path.name == "abc.mp4"


def test_download_video_reports_percentage_progress(monkeypatch, tmp_path):
    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.cmd = cmd
            self.stdout = iter(["[download]   7.5% of 10.00MiB\n", "[download] 100% of 10.00MiB\n"])

        def wait(self):
            Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc")
    progress: list[int] = []

    path = runner.download_video(request, tmp_path, "abc", progress=lambda value, _message: progress.append(value))

    assert path.name == "abc.mp4"
    assert 7 in progress
    assert 95 in progress or 100 in progress


def test_download_video_snapshots_windows_chrome_cookies_before_ytdlp(monkeypatch, tmp_path):
    user_data = tmp_path / "Google" / "Chrome" / "User Data"
    network_dir = user_data / "Default" / "Network"
    network_dir.mkdir(parents=True)
    (user_data / "Local State").write_text("{}", encoding="utf-8")
    (network_dir / "Cookies").write_text("sqlite", encoding="utf-8")
    browser_sources: list[str] = []
    snapshot_paths: list[Path] = []

    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            browser_source = cmd[cmd.index("--cookies-from-browser") + 1]
            browser_sources.append(browser_source)
            assert browser_source.startswith("chrome:")
            snapshot_profile = Path(browser_source.split(":", 1)[1])
            snapshot_paths.append(snapshot_profile)
            assert (snapshot_profile.parent / "Local State").exists()
            assert (snapshot_profile / "Network" / "Cookies").exists()
            self.stdout = iter([])

        def poll(self):
            return self.returncode

        def wait(self, timeout=None):
            Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

    monkeypatch.setattr(ytdlp_module.sys, "platform", "win32")
    monkeypatch.setattr(ytdlp_module, "build_runtime_args", lambda: ["--no-playlist"])
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path))
    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    path = runner.download_video(request, tmp_path, "abc")

    assert path.name == "abc.mp4"
    assert browser_sources and browser_sources[0] != "chrome"
    assert snapshot_paths and not snapshot_paths[0].exists()


def test_download_video_retries_without_browser_cookies_when_dpapi_decryption_fails(monkeypatch, tmp_path):
    calls = []

    class FakeProcess:
        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.cmd = cmd
            calls.append(cmd)
            if len(calls) == 1:
                self.stdout = iter([
                    "ERROR: Failed to decrypt with DPAPI. See https://github.com/yt-dlp/yt-dlp/issues/10927\n"
                ])
                self.returncode = 1
            else:
                self.stdout = iter([])
                self.returncode = 0

        def poll(self):
            return self.returncode

        def terminate(self):
            pass

        def kill(self):
            pass

        def wait(self, timeout=None):
            if self.returncode == 0:
                Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    path = runner.download_video(request, tmp_path, "abc")

    assert path.name == "abc.mp4"
    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]


def test_download_video_cleans_partial_files_before_public_retry_after_browser_cookie_failure(monkeypatch, tmp_path):
    calls = []

    class FakeProcess:
        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.cmd = cmd
            calls.append(cmd)
            if len(calls) == 1:
                self.stdout = iter([
                    "[download]   3.0% of 100.00MiB\n",
                    "ERROR: Failed to decrypt with DPAPI. See https://github.com/yt-dlp/yt-dlp/issues/10927\n",
                ])
                self.returncode = 1
            else:
                self.stdout = iter([])
                self.returncode = 0

        def poll(self):
            return self.returncode

        def terminate(self):
            pass

        def kill(self):
            pass

        def wait(self, timeout=None):
            if len(calls) == 1:
                (tmp_path / "abc.f399.mp4").write_text("partial video", encoding="utf-8")
                (tmp_path / "abc.mp4.part").write_text("partial merge", encoding="utf-8")
                (tmp_path / "abc4.mp4").write_text("other item", encoding="utf-8")
            else:
                assert not (tmp_path / "abc.f399.mp4").exists()
                assert not (tmp_path / "abc.mp4.part").exists()
                Path(tmp_path, "abc.mp4").write_text("video", encoding="utf-8")
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc", mode="browser", browser="chrome")

    path = runner.download_video(request, tmp_path, "abc")

    assert path.name == "abc.mp4"
    assert "--cookies-from-browser" in calls[0]
    assert "--cookies-from-browser" not in calls[1]
    assert not (tmp_path / "abc.f399.mp4").exists()
    assert not (tmp_path / "abc.mp4.part").exists()
    assert (tmp_path / "abc4.mp4").exists()


def test_download_video_failure_preserves_existing_cached_video(monkeypatch, tmp_path):
    existing = tmp_path / "abc.mp4"
    existing.write_text("existing video", encoding="utf-8")

    class FakeProcess:
        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.stdout = iter(["ERROR: ffmpeg not found. Please install or provide --ffmpeg-location\n"])

        def poll(self):
            return 1

        def wait(self, timeout=None):
            (tmp_path / "abc.f399.mp4").write_text("partial video", encoding="utf-8")
            return 1

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc")

    with pytest.raises(YtDlpError, match="缺少 ffmpeg"):
        runner.download_video(request, tmp_path, "abc")

    assert existing.read_text(encoding="utf-8") == "existing video"
    assert not (tmp_path / "abc.f399.mp4").exists()


def test_download_video_terminates_process_when_cancel_requested(monkeypatch, tmp_path):
    spawned = Event()
    terminated = Event()
    processes = []

    class BlockingStdout:
        def __iter__(self):
            return self

        def __next__(self):
            if not terminated.wait(2):
                raise AssertionError("download process was not terminated after cancellation")
            raise StopIteration

    class FakeProcess:
        returncode = 1

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.cmd = cmd
            self.stdout = BlockingStdout()
            self.terminate_called = False
            processes.append(self)
            spawned.set()

        def poll(self):
            return self.returncode if terminated.is_set() else None

        def terminate(self):
            self.terminate_called = True
            terminated.set()

        def kill(self):
            terminated.set()

        def wait(self, timeout=None):
            terminated.wait(timeout or 2)
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc")

    with pytest.raises(YtDlpCancelled):
        runner.download_video(request, tmp_path, "abc", should_cancel=lambda: spawned.is_set())

    assert processes[0].terminate_called


def test_download_video_explains_missing_ffmpeg(monkeypatch, tmp_path):
    class FakeProcess:
        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            self.stdout = iter(["ERROR: ffmpeg not found. Please install or provide --ffmpeg-location\n"])

        def wait(self):
            return 1

    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    runner = YtDlpRunner(binary="yt-dlp")
    request = DownloadRequest(url="https://www.youtube.com/watch?v=abc")

    with pytest.raises(YtDlpError, match="缺少 ffmpeg"):
        runner.download_video(request, tmp_path, "abc")


def test_probe_local_video_duration_returns_none_when_ffprobe_is_missing(monkeypatch, tmp_path):
    source = tmp_path / "Lesson.mp4"
    source.write_bytes(b"video")

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        raise FileNotFoundError("ffprobe")

    monkeypatch.setattr("subprocess.run", fake_run)

    assert YtDlpRunner().probe_local_video_duration(source) is None


def test_extract_audio_file_uses_runtime_tool_paths_for_ffmpeg(monkeypatch, tmp_path):
    runtime_ffmpeg_dir = tmp_path / "runtime-tools" / "ffmpeg"
    executable_name = "ffmpeg.exe" if sys.platform == "win32" else "ffmpeg"
    _fake_executable(runtime_ffmpeg_dir / executable_name)
    source = tmp_path / "video.mp4"
    source.write_bytes(b"video")
    calls = []

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        Path(cmd[-1]).write_text("audio", encoding="utf-8")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    monkeypatch.setenv("PATH", str(tmp_path / "empty-path"))
    monkeypatch.setenv("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", str(runtime_ffmpeg_dir))
    monkeypatch.setattr("subprocess.run", fake_run)

    audio = _extract_audio_file(source, tmp_path, "abc")

    assert audio == tmp_path / "abc.wav"
    assert calls[0][0] == "ffmpeg"


def test_extract_asr_reports_progress_and_simplifies_chinese(monkeypatch, tmp_path):
    calls = []

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        if "--extract-audio" in cmd:
            Path(tmp_path, "abc.wav").write_text("audio", encoding="utf-8")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            calls.append(cmd)
            Path(tmp_path, "abc.vtt").write_text(
                "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n這是一個測試\n",
                encoding="utf-8",
            )

        def communicate(self, timeout=None):
            return "", ""

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("subprocess.Popen", FakeProcess)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/whisper" if name == "whisper" else None)
    runner = YtDlpRunner(binary="yt-dlp")
    progress: list[int] = []

    result = runner.extract_asr(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", subtitle_source="asr"),
        tmp_path,
        "abc",
        progress=lambda value, _message: progress.append(value),
    )

    assert result[0].text == "这是一个测试"
    assert progress[0] == 3
    assert max(progress) >= 90


def test_run_whisper_asr_terminates_process_when_cancel_requested(monkeypatch, tmp_path):
    audio = tmp_path / "abc.wav"
    audio.write_text("audio", encoding="utf-8")
    spawned = Event()
    terminated = Event()

    class BlockingWhisperProcess:
        returncode = None

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            spawned.set()

        def communicate(self, timeout=None):
            raise subprocess.TimeoutExpired(["whisper"], timeout)

        def poll(self):
            return self.returncode

        def terminate(self):
            self.returncode = -15
            terminated.set()

        def kill(self):
            self.returncode = -9
            terminated.set()

        def wait(self, timeout=None):
            self.returncode = self.returncode if self.returncode is not None else -15
            return self.returncode

    monkeypatch.setattr("subprocess.Popen", BlockingWhisperProcess)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/whisper" if name == "whisper" else None)

    with pytest.raises(YtDlpCancelled):
        _run_whisper_asr(audio, tmp_path, should_cancel=lambda: spawned.is_set())

    assert terminated.is_set()


def test_extract_asr_terminates_audio_extraction_when_cancel_requested(monkeypatch, tmp_path):
    spawned = Event()
    terminated = Event()

    class BlockingAudioProcess:
        returncode = None

        def __init__(self, cmd, stdout=None, stderr=None, text=None, **_kwargs):
            spawned.set()

        def communicate(self):
            assert terminated.wait(2)
            return "", ""

        def poll(self):
            return self.returncode

        def terminate(self):
            self.returncode = -15
            terminated.set()

        def kill(self):
            self.returncode = -9
            terminated.set()

        def wait(self, timeout=None):
            self.returncode = self.returncode if self.returncode is not None else -15
            return self.returncode

    def unexpected_run(*_args, **_kwargs):
        raise AssertionError("ASR audio extraction should use a cancellable process")

    monkeypatch.setattr("subprocess.run", unexpected_run)
    monkeypatch.setattr("subprocess.Popen", BlockingAudioProcess)
    runner = YtDlpRunner(binary="yt-dlp")

    with pytest.raises(YtDlpCancelled):
        runner.extract_asr(
            ExtractRequest(url="https://www.youtube.com/watch?v=abc", subtitle_source="asr"),
            tmp_path,
            "abc",
            should_cancel=lambda: spawned.is_set(),
        )

    assert terminated.is_set()


def test_extract_asr_finds_whisper_from_current_virtualenv_when_path_is_missing(monkeypatch, tmp_path):
    calls = []
    script_dir = tmp_path / ".venv" / ("Scripts" if sys.platform == "win32" else "bin")
    script_dir.mkdir(parents=True)
    python_name = "python.exe" if sys.platform == "win32" else "python"
    whisper_name = "whisper.exe" if sys.platform == "win32" else "whisper"
    python_path = script_dir / python_name
    whisper_path = script_dir / whisper_name
    python_path.write_text("", encoding="utf-8")
    whisper_path.write_text("", encoding="utf-8")

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        Path(tmp_path, "abc.wav").write_text("audio", encoding="utf-8")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    class FakeProcess:
        returncode = 0

        def __init__(self, cmd, stdout, stderr, text, **_kwargs):
            calls.append(cmd)
            Path(tmp_path, "abc.vtt").write_text(
                "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n",
                encoding="utf-8",
            )

        def communicate(self, timeout=None):
            return "", ""

    monkeypatch.setattr(sys, "executable", str(python_path))
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/ffmpeg" if name == "ffmpeg" else None)
    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("subprocess.Popen", FakeProcess)

    runner = YtDlpRunner(binary="yt-dlp")
    result = runner.extract_asr_from_file(tmp_path / "video.mp4", tmp_path, "abc")

    assert result[0].text == "Hi"
    assert Path(calls[-1][0]) == whisper_path


def test_online_asr_extracts_and_compresses_audio_before_transcription(monkeypatch, tmp_path):
    calls = []

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        if "bestaudio/best" in cmd:
            Path(cmd[cmd.index("--output") + 1] % {"ext": "m4a"}).write_text("audio", encoding="utf-8")
        elif cmd[0] == "ffmpeg":
            Path(cmd[-1]).write_bytes(b"mp3")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/ffmpeg" if name == "ffmpeg" else None)
    monkeypatch.setattr(
        "course_navigator.online_asr._transcribe_chunk",
        lambda provider, service, audio_path, language, should_cancel=None: {
            "segments": [{"start": 0.0, "end": 1.5, "text": "online transcript"}]
        },
    )

    result = extract_online_asr_transcript(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", subtitle_source="online_asr"),
        tmp_path,
        "abc",
        "yt-dlp",
        OnlineAsrSettings(provider="xai", xai={"api_key": "xai-test"}),
    )

    yt_dlp_cmd = next(cmd for cmd in calls if cmd[0] == "yt-dlp")
    assert "--remote-components" not in yt_dlp_cmd
    assert "--no-playlist" in yt_dlp_cmd
    assert "--extract-audio" not in yt_dlp_cmd
    assert yt_dlp_cmd[yt_dlp_cmd.index("--format") + 1] == "bestaudio/best"
    ffmpeg_cmd = next(cmd for cmd in calls if cmd[0] == "ffmpeg")
    download = Path(ffmpeg_cmd[ffmpeg_cmd.index("-i") + 1])
    assert download.name == "abc.online-source.m4a"
    assert not download.parent.exists()
    assert "-b:a" in ffmpeg_cmd
    assert ffmpeg_cmd[ffmpeg_cmd.index("-b:a") + 1] == "64k"
    assert result[0].text == "online transcript"


def test_online_asr_local_source_encodes_once_then_offsets_chunks(monkeypatch, tmp_path):
    from course_navigator import online_asr

    source = tmp_path / "source.mp4"
    source.write_bytes(b"original")
    commands = []
    requests = []

    def run(cmd, should_cancel):
        commands.append(cmd)
        Path(cmd[-1]).write_bytes(b"encoded")
        return subprocess.CompletedProcess(cmd, 0)

    def transcribe(provider, service, audio_path, language, should_cancel):
        requests.append(audio_path.name)
        return {"segments": [{"start": 1, "end": 3, "text": audio_path.stem}]}

    monkeypatch.setattr(online_asr, "resolve_tool", lambda name: name)
    monkeypatch.setattr(online_asr, "_run_media_command", run)
    monkeypatch.setattr(online_asr, "DEFAULT_CHUNK_LIMIT_BYTES", 4)
    monkeypatch.setattr(online_asr, "_audio_duration", lambda path: 100)
    monkeypatch.setattr(online_asr, "_transcribe_chunk", transcribe)
    result = extract_online_asr_transcript(
        ExtractRequest(url="https://example.org/lesson", subtitle_source="online_asr"),
        tmp_path, "lesson", None, OnlineAsrSettings(provider="custom", custom={
            "api_key": "mock", "base_url": "http://127.0.0.1", "model": "mock",
        }), source_video_path=source,
    )
    assert len(commands) == 3
    assert commands[0][commands[0].index("-i") + 1] == str(source)
    assert all(cmd[-1].endswith(".mp3") for cmd in commands)
    assert commands[0][commands[0].index("-map_metadata") + 1] == "-1"
    assert commands[0][commands[0].index("-map_chapters") + 1] == "-1"
    assert [cmd[cmd.index("-ss") + 1] for cmd in commands[1:]] == ["0.000", "45.000"]
    assert [cmd[cmd.index("-t") + 1] for cmd in commands[1:]] == ["55.000", "55.000"]
    assert requests == ["lesson.online-asr.part-001.mp3", "lesson.online-asr.part-002.mp3"]
    assert [(s.start, s.end) for s in result] == [(1, 3), (46, 48)]
    assert source.read_bytes() == b"original"


def test_online_asr_cleans_combined_download_on_cancel(monkeypatch, tmp_path):
    from course_navigator import online_asr

    def download(request, target, *args, **kwargs):
        (target / "source.mp4").write_bytes(b"combined")
        (target / "source.part").write_bytes(b"incomplete")
        raise YtDlpCancelled("cancelled")

    monkeypatch.setattr(online_asr, "_extract_audio", download)
    with pytest.raises(YtDlpCancelled):
        extract_online_asr_transcript(
            ExtractRequest(url="https://example.org/lesson", subtitle_source="online_asr"),
            tmp_path, "lesson", None, OnlineAsrSettings(provider="xai", xai={"api_key": "mock"}),
        )
    assert not list(tmp_path.iterdir())


def test_online_asr_stops_before_audio_work_when_cancel_requested(tmp_path):
    with pytest.raises(YtDlpCancelled, match="ASR was cancelled"):
        extract_online_asr_transcript(
            ExtractRequest(url="https://www.youtube.com/watch?v=abc", subtitle_source="online_asr"),
            tmp_path,
            "abc",
            "yt-dlp",
            OnlineAsrSettings(provider="xai", xai={"api_key": "xai-test"}),
            should_cancel=lambda: True,
        )


def test_online_asr_compress_audio_uses_runtime_tool_paths_for_ffmpeg(monkeypatch, tmp_path):
    runtime_ffmpeg_dir = tmp_path / "runtime-tools" / "ffmpeg"
    executable_name = "ffmpeg.exe" if sys.platform == "win32" else "ffmpeg"
    _fake_executable(runtime_ffmpeg_dir / executable_name)
    source = tmp_path / "source.wav"
    source.write_text("audio", encoding="utf-8")
    target = tmp_path / "target.mp3"
    calls = []

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        Path(cmd[-1]).write_bytes(b"mp3")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    monkeypatch.setenv("PATH", str(tmp_path / "empty-path"))
    monkeypatch.setenv("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", str(runtime_ffmpeg_dir))
    monkeypatch.setattr("subprocess.run", fake_run)

    assert _compress_audio(source, target) == target
    assert calls[0][0] == "ffmpeg"


def test_online_asr_audio_duration_returns_zero_when_ffprobe_is_missing(monkeypatch, tmp_path):
    audio = tmp_path / "audio.mp3"
    audio.write_bytes(b"mp3")
    monkeypatch.setenv("PATH", str(tmp_path / "empty-path"))
    monkeypatch.delenv("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", raising=False)
    monkeypatch.setattr("course_navigator.processes.DEFAULT_TOOL_DIRS", ())

    assert _audio_duration(audio) == 0.0


def test_online_asr_retries_plain_browser_with_profile_when_login_required(monkeypatch, tmp_path):
    calls = []

    class FailedLoginResult:
        returncode = 1
        stdout = ""
        stderr = "ERROR: [youtube] abc: Sign in to confirm you are not a bot"

    class SuccessResult:
        returncode = 0
        stdout = ""
        stderr = ""

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        if "bestaudio/best" in cmd:
            if len([call for call in calls if "bestaudio/best" in call]) == 1:
                return FailedLoginResult()
            Path(cmd[cmd.index("--output") + 1] % {"ext": "m4a"}).write_text("audio", encoding="utf-8")
            return SuccessResult()
        if cmd[0] == "ffmpeg":
            Path(cmd[-1]).write_bytes(b"mp3")
        return SuccessResult()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/ffmpeg" if name == "ffmpeg" else None)
    monkeypatch.setattr(ytdlp_module, "_browser_cookie_profile_sources", lambda browser: [f"{browser}:Default"])
    monkeypatch.setattr(
        "course_navigator.online_asr._transcribe_chunk",
        lambda provider, service, audio_path, language, should_cancel=None: {
            "segments": [{"start": 0.0, "end": 1.5, "text": "online transcript"}]
        },
    )

    result = extract_online_asr_transcript(
        ExtractRequest(
            url="https://www.youtube.com/watch?v=abc",
            mode="browser",
            browser="chrome",
            subtitle_source="online_asr",
        ),
        tmp_path,
        "abc",
        "yt-dlp",
        OnlineAsrSettings(provider="xai", xai={"api_key": "xai-test"}),
    )

    yt_dlp_calls = [cmd for cmd in calls if "bestaudio/best" in cmd]
    assert yt_dlp_calls[0][yt_dlp_calls[0].index("--cookies-from-browser") + 1] == "chrome"
    assert yt_dlp_calls[1][yt_dlp_calls[1].index("--cookies-from-browser") + 1] == "chrome:Default"
    assert result[0].text == "online transcript"


def test_online_asr_defaults_to_standalone_ytdlp(monkeypatch, tmp_path):
    calls = []

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        calls.append(cmd)
        if "bestaudio/best" in cmd:
            Path(cmd[cmd.index("--output") + 1] % {"ext": "m4a"}).write_text("audio", encoding="utf-8")
        elif cmd[0] == "ffmpeg":
            Path(cmd[-1]).write_bytes(b"mp3")
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    monkeypatch.setattr("subprocess.run", fake_run)
    monkeypatch.setattr("shutil.which", lambda name, **_kwargs: "/usr/bin/ffmpeg" if name == "ffmpeg" else None)
    monkeypatch.setattr(
        "course_navigator.online_asr._transcribe_chunk",
        lambda provider, service, audio_path, language, should_cancel=None: {
            "segments": [{"start": 0.0, "end": 1.5, "text": "online transcript"}]
        },
    )

    extract_online_asr_transcript(
        ExtractRequest(url="https://www.youtube.com/watch?v=abc", subtitle_source="online_asr"),
        tmp_path,
        "abc",
        None,
        OnlineAsrSettings(provider="xai", xai={"api_key": "xai-test"}),
    )

    assert Path(calls[0][0]).stem == "yt-dlp"


def test_online_asr_turns_provider_http_errors_into_user_errors(monkeypatch, tmp_path):
    audio = tmp_path / "sample.mp3"
    audio.write_bytes(b"mp3")

    class FakeResponse:
        status_code = 401
        headers = {"content-type": "application/json"}
        text = '{"error":{"message":"bad auth"}}'

        def json(self):
            return {"error": {"message": "bad auth"}}

    monkeypatch.setattr("httpx.post", lambda *args, **kwargs: FakeResponse())

    with pytest.raises(YtDlpError, match="HTTP 401.*bad auth"):
        _transcribe_chunk("openai", OnlineAsrServiceConfig(api_key="secret"), audio, "zh-CN")


def test_xai_online_asr_omits_format_when_language_is_auto(monkeypatch, tmp_path):
    audio = tmp_path / "sample.mp3"
    audio.write_bytes(b"mp3")
    captured = {}

    class FakeResponse:
        status_code = 200
        headers = {"content-type": "application/json"}
        text = "{}"

        def json(self):
            return {"words": [{"word": "hello", "start": 0, "end": 0.5}]}

    def fake_post(endpoint, headers, data, files, timeout):
        captured["endpoint"] = endpoint
        captured["data"] = dict(data)
        return FakeResponse()

    monkeypatch.setattr("httpx.post", fake_post)

    payload = _transcribe_chunk("xai", OnlineAsrServiceConfig(api_key="secret"), audio, "auto")

    assert payload == {"words": [{"word": "hello", "start": 0, "end": 0.5}]}
    assert captured["endpoint"] == "https://api.x.ai/v1/stt"
    assert "format" not in captured["data"]
    assert "language" not in captured["data"]


def test_xai_online_asr_uses_format_only_for_supported_language(monkeypatch, tmp_path):
    audio = tmp_path / "sample.mp3"
    audio.write_bytes(b"mp3")
    calls = []

    class FakeResponse:
        status_code = 200
        headers = {"content-type": "application/json"}
        text = "{}"

        def json(self):
            return {"words": [{"word": "hello", "start": 0, "end": 0.5}]}

    def fake_post(endpoint, headers, data, files, timeout):
        calls.append(dict(data))
        return FakeResponse()

    monkeypatch.setattr("httpx.post", fake_post)

    _transcribe_chunk("xai", OnlineAsrServiceConfig(api_key="secret"), audio, "en")
    _transcribe_chunk("xai", OnlineAsrServiceConfig(api_key="secret"), audio, "zh-CN")

    assert calls[0]["language"] == "en"
    assert calls[0]["format"] == "true"
    assert "language" not in calls[1]
    assert "format" not in calls[1]


def test_online_asr_splits_large_compressed_audio(monkeypatch, tmp_path):
    audio = tmp_path / "lesson.mp3"
    audio.write_bytes(b"0" * 101)
    chunks_created = []

    def fake_duration(path):
        return 120.0

    def fake_run(cmd, capture_output, text, check, **_kwargs):
        chunk_path = Path(cmd[-1])
        chunk_path.write_bytes(b"chunk")
        chunks_created.append(chunk_path)
        return type("Result", (), {"returncode": 0, "stderr": "", "stdout": ""})()

    monkeypatch.setattr("course_navigator.online_asr._audio_duration", fake_duration)
    monkeypatch.setattr("subprocess.run", fake_run)

    chunks = _audio_chunks(audio, "lesson", tmp_path, limit_bytes=50)

    assert len(chunks) == 3
    assert chunks[0][1] == 0.0
    assert chunks[1][1] < 40.1
    assert all(path.exists() for path in chunks_created)


def test_online_asr_parses_segment_and_word_timestamp_payloads():
    segment_result = _segments_from_payload(
        {"segments": [{"start": 1.0, "end": 2.0, "text": "Segment text"}]},
        offset=10,
    )
    word_result = _segments_from_payload(
        {
            "words": [
                {"word": "你", "start": 0.0, "end": 0.2},
                {"word": "好", "start": 0.2, "end": 0.4},
            ]
        },
        offset=3,
    )

    assert segment_result[0].start == 11
    assert segment_result[0].text == "Segment text"
    assert word_result[0].start == 3
    assert word_result[0].text == "你好"


def test_find_newest_subtitle_handles_removed_directory(tmp_path):
    assert ytdlp_module._find_newest_subtitle(tmp_path / "removed") is None


def make_metadata(
    language: str | None,
    subtitles: list[str],
    automatic_captions: list[str],
    title: str = "A Lesson",
    extractor: str = "youtube",
) -> VideoMetadata:
    return VideoMetadata(
        id="abc123",
        title=title,
        duration=125,
        webpage_url="https://example.com/watch",
        extractor=extractor,
        language=language,
        subtitles=subtitles,
        automatic_captions=automatic_captions,
    )
