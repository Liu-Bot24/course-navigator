import hashlib
import io
import json
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

from course_navigator import extractor as ext
from course_navigator.online_asr import _yt_dlp_command_prefix
from course_navigator.ytdlp import YtDlpRunner


@pytest.fixture
def release(tmp_path, monkeypatch):
    monkeypatch.setenv(ext.ROOT_ENV, str(tmp_path))
    monkeypatch.setattr(ext, "WINDOWS", True)
    monkeypatch.setattr(ext, "resolve_tool", lambda _: Path("bundled-tool"))
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w") as z:
        z.writestr(ext.PROGRAM, b"2026.12.12")
        z.writestr("_internal/yt_dlp_ejs/yt/solver/core.min.js", "solver")
    files = {
        "latest": b'{"tag_name": "2026.12.12"}',
        "SHA2-256SUMS": f"{hashlib.sha256(archive.getvalue()).hexdigest()}  {ext.ASSET}\n".encode(),
        ext.ASSET: archive.getvalue(),
    }

    def download(url, limit):
        assert url.startswith(("https://api.github.com/repos/yt-dlp/yt-dlp/releases/",
                               "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/"))
        return files[url.split("/")[-1]]

    monkeypatch.setattr(ext, "_download", download)
    monkeypatch.setattr(ext, "_version", lambda path: "2026.12.06" if path == "bundled-tool" else Path(path).read_text())
    return files


def test_first_update_self_check_and_rollback(tmp_path, release):
    with ext.pin_extractor():
        assert "已更新" in ext.change_version(tmp_path, False)
        assert YtDlpRunner().command_prefix() == ["bundled-tool"]
    active = ext.extractor_binary()
    assert Path(active).is_relative_to(tmp_path)
    assert "最新" in ext.change_version(tmp_path, False)
    assert "已回退" in ext.change_version(tmp_path, True)
    assert ext.extractor_binary() == "bundled-tool"
    assert Path(active).exists()


def test_lease_survives_multiple_updates_and_is_collected_on_release(tmp_path, release):
    ext.change_version(tmp_path, False)
    with ext.pin_extractor():
        first = ext.extractor_binary()
        for version in ("2026.12.13", "2026.12.14"):
            key = version + "-" + "f" * 32
            folder = tmp_path / key
            folder.mkdir()
            (folder / ext.PROGRAM).write_text(version)
            ext._switch(tmp_path, key, ext._read(tmp_path)[0])
        assert Path(first).is_file()
        assert _yt_dlp_command_prefix(None) == YtDlpRunner().command_prefix() == [first]
        with ThreadPoolExecutor(1) as pool:
            assert pool.submit(ext.extractor_binary).result() == str(folder / ext.PROGRAM)
    assert not Path(first).exists()
    assert len([p for p in tmp_path.iterdir() if p.is_dir()]) == 2


@pytest.mark.parametrize("problem", ["hash", "filename", "self-check", "version", "no-ejs"])
def test_broken_release_cannot_switch(tmp_path, release, problem):
    if problem == "hash":
        release[ext.ASSET] += b"!"
    elif problem == "filename":
        release["SHA2-256SUMS"] = release["SHA2-256SUMS"].replace(ext.ASSET.encode(), b"other")
    elif problem == "version":
        release["latest"] = json.dumps({"tag_name": "../../bad"}).encode()
    else:
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as z:
            z.writestr(ext.PROGRAM, "2026.12.01")
            if problem == "self-check":
                z.writestr("_internal/yt_dlp_ejs/yt/solver/core.min.js", "solver")
        release[ext.ASSET] = data.getvalue()
        release["SHA2-256SUMS"] = f"{hashlib.sha256(data.getvalue()).hexdigest()}  {ext.ASSET}".encode()
    with pytest.raises(ValueError):
        ext.change_version(tmp_path, False)
    assert ext.extractor_binary() == "bundled-tool"
    assert not any(p.is_dir() for p in tmp_path.iterdir())


def test_no_previous_and_untrusted_state(tmp_path, release):
    with pytest.raises(ValueError, match="暂无"):
        ext.change_version(tmp_path, True)
    (tmp_path / "state.json").write_text('{"active":"../elsewhere"}')
    with pytest.raises(ValueError, match="无效"):
        ext.extractor_binary()
