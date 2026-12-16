"""Describe offline inputs for the feature-gated Rust runner.

The original tests use threading.Event barriers and a few local spy variables.
Bridge those through files, without invoking any Python media implementation.
"""
import json
import threading
import time
from pathlib import Path


class Barrier:
    def __init__(self, directory):
        self.directory = directory

    def set(self):
        (self.directory / "release").touch()

    def wait(self, timeout):
        until = time.monotonic() + timeout
        while time.monotonic() < until:
            if (self.directory / "started").exists():
                return True
            time.sleep(0.005)
        return False


def scenario(name, params, runner, spies):
    case = type(runner).__name__
    meta = {}
    fake = {"metadata": meta}
    if any(cls.__name__ == "FakeLocalVideoRunner" for cls in type(runner).__mro__):
        fake.update(duration=67.5, asr=[dict(start=0, end=2, text="Local transcript")])
    if case == "LessonRunner":
        meta["extractor"] = "generic"
        fake["sequence"] = [dict(id="first-lesson", title="First Lesson"),
                            dict(id="second-lesson", title="Second Lesson")]
    if case == "DeepLearningRunner":
        meta["title"] = "AI Prompting for Everyone - DeepLearning.AI (1)"
    if case == "NoDurationRunner":
        meta["duration"] = None
        fake["lines"] = [dict(start=0, end=12, text="Opening idea."), dict(start=12, end=98.5, text="Closing idea.")]
    if case in {"NoSubtitleRunner", "AsrFallbackRunner", "SourceFirstOnlineFallbackRunner", "AdvertisedSubtitleRunner"}:
        fake["subtitle_error"] = "yt-dlp did not produce a subtitle file"
        if case != "AdvertisedSubtitleRunner":
            meta["subtitles"] = []
    if case in {"ForceAsrRunner", "AudioProducingAsrRunner", "AsrFallbackRunner"}:
        fake.update(online=False, asr=[dict(start=0, end=3, text=(
            "ASR transcript line." if case == "AsrFallbackRunner" else "Forced ASR line."))])
    if case == "AudioProducingAsrRunner":
        fake.update(audio=True, threshold=5)
    if case in {"OnlineAsrRunner", "SourceFirstOnlineFallbackRunner"}:
        meta["language"] = "en"
        fake.update(online=True, asr=[dict(start=0, end=2.5, text="Online ASR line.")])
        if case == "SourceFirstOnlineFallbackRunner":
            fake["asr"] = [dict(start=0, end=3, text="Online fallback line.")]
    if "local_video_extract_job" in name and "online_asr" in name:
        text = "Online fallback transcript" if "source_first" in name else "Online transcript"
        fake.update(online=True, asr=[dict(start=0, end=2, text=text)])
    if case == "FailingLocalAsrRunner":
        fake["asr_error"] = "local ASR engine unavailable"
    if case == "OddIdRunner":
        meta["id"] = "../odd/id"
    if case == "WorkspaceRunner":
        fake["write_vtt"] = True
    if case == "FailingDownloadRunner":
        fake["download_error"] = True
    if case == "SourceIds" or name == "test_deleting_course_cancels_unbound_extraction":
        fake["query_id"] = True
    if case == "UnknownIdentity":
        meta.update(id="unknown", extractor="unknown")
    if case == "SameId":
        meta["extractor"] = params["extractor"]
    if case == "FileRunner":
        fake["suffix"] = params["suffix"]
    if case == "ChangedId":
        fake["sequence"] = [{}, {"id": "different-video"}]
    if case == "Resolving":
        fake["sequence"] = [dict(id=params.get("initial_id", "unknown"), extractor=params.get("initial_extractor", "youtube"))]
    if "picker" in name or "workspace_copy" in name or "remote_to_workspace" in name:
        fake["paths"] = [str(spies[key]) for key in ("replacement", "source", "selected", "chosen", "video")
                         if isinstance(spies.get(key), Path)]
        if "reports_picker_failures" in name:
            fake["picker_error"] = "picker command missing"
    if "running_extract" in name or case == "BlockingLocalRunner":
        fake["pause"] = "asr"
    if "running_download" in name or "transcript_edit_does_not" in name:
        fake["pause"] = "download"
    if case == "BlockingRunner":
        fake["pause"] = "subtitles"
    if case == "PausedMetadata" or "unknown_alias" in name or "unresolved_identity_upgrade_rejects" in name:
        fake.update(pause="metadata", at=2)
    if "extraction_keeps_user" in name:
        fake.update(pause=params["window"], at=2 if params["window"] == "metadata" else 1)
    if "caching_same_video" in name:
        fake.update(pause="subtitles", at=2)
    if "playback_refresh" in name:
        fake.update(pause="metadata", at=2)
        if "latest_transcript" in name:
            meta["duration"] = None
        else:
            fake["sequence"] = [dict(stream_url=f"https://cdn.test/{s}.m3u8") for s in ("new", "old", "new")]
    if "stale_workspace_picker" in name:
        fake["pause"] = "picker"
    if "delete_during_workspace_copy" in name:
        fake["pause"] = "copy"
    if "stale_local_video_delete" in name:
        fake["pause"] = "detach"
    if case == "AudioRunner":
        fake.update(pause="lease", audio=True)
    if case == "Blocking":
        fake["pause"] = "subtitles" if params["kind"] == "extract" else "download"
    if case == "HlsRunner":
        meta["hls_manifest_url"] = spies["manifest"]
        fake["manifest"] = True
    if case == "Changing":
        field = params["field"]
        fake["sequence"] = [{}, {field: "Teacher B" if field == "uploader" else "https://cdn.example.com/new.m3u8"}]
    if case == "EnglishVideo":
        meta.update(language="en")
    if case == "ChineseTrack":
        meta.update(language="en", subtitles=["zh-CN"])
        fake["lines"] = [dict(start=0, end=3, text="这是所选中文字幕。")]
    if case == "TrackRunner":
        if "text" in params:
            fake["lines"] = [dict(start=0, end=4, text=params["text"])]
        meta.update(extractor="bilibili", subtitles=[params["track"]])
    return fake


def attach(client, directory, runner, spies, name):
    lock = threading.Lock()
    observed = set()

    def capture(response):
        with lock:
            if "partial_generation_writes" in name and (directory / "writes").exists():
                spies["write_log"]()[:] = (directory / "writes").read_text().splitlines()
            for key in ("fetch", "asr", "picker", "subtitle"):
                path = directory / key
                if key in observed or not path.exists():
                    continue
                try:
                    value = json.loads(path.read_bytes())
                except (PermissionError, json.JSONDecodeError):
                    continue
                observed.add(key)
                if key == "fetch" and hasattr(runner, "fetch_count"):
                    runner.fetch_count = value
                if key == "picker" and "picker_modes" in spies:
                    spies["picker_modes"].append(value)
                if key == "subtitle":
                    for attr in ("subtitle_called", "extract_called"):
                        if hasattr(runner, attr):
                            setattr(runner, attr, True)
                    if "workspace_keeps" in name:
                        spies["captured"]["subtitle_dir"] = Path(value)
                    if "safe_id_for_subtitle" in name:
                        assert Path(value).resolve().is_relative_to(spies["tmp_path"] / "subtitles")
                        assert ".." not in Path(value).parts
                if key == "asr":
                    if "operation_paths" in spies:
                        spies["operation_paths"].append(Path(value["operation"]))
                    if isinstance(spies.get("captured"), dict):
                        fields = ("provider", "language") if "source_first" in name else ("provider", "language", "binary", "item_id")
                        if value["source_video_path"]:
                            fields = ("source_video_path", "yt_dlp_binary", "provider")
                        for field in fields:
                            spies["captured"][field] = Path(value[field]) if field == "source_video_path" else value[field]

    client.event_hooks["response"].append(capture)
