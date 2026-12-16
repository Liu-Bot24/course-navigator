"""Differential tests. Only the opt-in, already copied corpus may contain real courses."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import shutil
import threading
import time
import uuid

from fastapi.testclient import TestClient
import pytest

from course_navigator.app import create_app
from course_navigator.config import Settings
from course_navigator.library import CourseLibrary
from course_navigator.models import CourseItem
from test_app import FakeRunner


def python_client(root, env=None):
    return TestClient(create_app(settings=Settings(data_dir=root, workspace_dir=root),
                                 runner=FakeRunner(), env_path=env, web_dist_dir=None),
                      base_url="http://127.0.0.1")


def course(key="a"):
    return dict(id=key, instance_id=key * 32, title="课程 😀", created_at="2026-06-02T12:00:00Z",
                source_url="https://example.invalid/lesson", collection_title="模拟课程",
                transcript=[dict(start=1.2345, end=7, text="  hello  ")], transcript_language="en",
                metadata=dict(id=key, title="Title", webpage_url="example", extractor="example"),
                study=dict(one_line="摘要", time_map=[], outline=[], detailed_notes="", high_fidelity_text="",
                           translated_transcript=[dict(start=1.2345, end=7, text="译文")]))


def seed(tmp):
    source = tmp / "seed"
    lib = CourseLibrary(source)
    for key in "abcdef":
        item = CourseItem(**course(key))
        if key in "ac":
            item.course_index = 3 if key == "a" else 1
        item.created_at = f"2026-06-0{ord(key)-96}T12:00:00Z"
        lib.save(item)
    (source / "items/bad.json").write_bytes(b"{broken")
    (source / "items/broken.json").write_bytes(b"[]")
    (source / "items/incomplete.json").write_bytes(b'{"id":"incomplete"}')
    (source / "subtitles").mkdir()
    (source / "subtitles/cache.MP3").write_bytes(b"cache")
    (source / "subtitles/cache.srt").write_bytes(b"text")
    (source / ".env").write_text("# unmanaged\nOTHER=preserved\n", encoding="utf8")
    return [Path(shutil.copytree(source, tmp / name)) for name in ("python", "rust")]


@contextmanager
def block_writer(path):
    with path.open("r+b") as f:
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(f.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(f, fcntl.LOCK_EX)
        yield


def conflict(client, root, python, monkeypatch):
    # Hold each backend between snapshot and commit. The competing disk writer
    # changes only the title. Neither server's result or status is stubbed.
    entered, release = threading.Event(), threading.Event()
    update = CourseLibrary.update

    def wait(self, *args, **kwargs):
        entered.set()
        assert release.wait(5)
        return update(self, *args, **kwargs)

    with ThreadPoolExecutor(1) as pool, monkeypatch.context() as patch:
        if python:
            patch.setattr(CourseLibrary, "update", wait)
        with block_writer(root / ".navigator.lock") if not python else nullcontext():
            pending = pool.submit(client.patch, "/api/items/a", json={"title": "late"})
            if python:
                assert entered.wait(5)
            else:
                time.sleep(.15)
                assert not pending.done()
            lib = CourseLibrary(root)
            lib.save(lib.get("a").model_copy(update={"title": "winner"}))
            release.set()
        response = pending.result(timeout=5)
        assert response.status_code == 409
        return response.json()


def test_sequence(tmp_path, rust_client, monkeypatch):
    left, right = seed(tmp_path)
    clients = python_client(left, left / ".env"), rust_client(right, env_path=right / ".env")

    def both(method, path, expected=200, **kwargs):
        a, b = [c.request(method, "/api/" + path, **kwargs) for c in clients]
        assert a.status_code == b.status_code == expected
        assert a.json() == b.json()
        return b.json()

    def disk():
        for p in (left / "items").glob("*.json"):
            assert p.read_bytes() == (right / "items" / p.name).read_bytes()
        assert sorted(p.name for p in (left / "items").iterdir()) == sorted(p.name for p in (right / "items").iterdir())

    assert [v["id"] for v in both("GET", "items")] == list("cafedb")
    both("GET", "library-summary")
    assert len(both("GET", "library-errors")) == 3
    both("GET", "items/missing", 404)
    both("GET", "jobs/unknown", 404)
    both("POST", "jobs/unknown/cancel", 404)
    both("PATCH", "items/a", json=dict(title="新题", translated_title="Updated", course_index=1e-5))
    disk()
    both("PUT", "items/a/transcript", json={"transcript": [dict(start=1.235, end=7, text="hello")]})
    disk()
    edited = both("PUT", "items/a/transcript", json={"transcript": [dict(start=0, end=1e16, text="换行\n😀")],
                                                     "language": None})
    assert edited["study"]["translated_transcript"] == []
    disk()
    assert conflict(clients[0], left, True, monkeypatch) == conflict(clients[1], right, False, monkeypatch)
    disk()
    both("PUT", "library-state", json={"manual_collections": [" A", "A", "B"],
                                      "collection_group_assignments": {" Z": "1", "C ": "2 "}})
    assert (left / "library-state.json").read_bytes() == (right / "library-state.json").read_bytes()
    both("GET", "library-state")
    both("DELETE", "items/b")
    both("GET", "items/b", 404)
    disk()
    both("PUT", "settings/asr-search", json={"enabled": True, "min_confidence": 0, "provider": "firecrawl"})
    both("PUT", "settings/online-asr", json={"provider": "custom", "custom": {"model": "asr", "base_url": "http://localhost"}})
    both("PUT", "settings/model", json={"profiles": [dict(id="p", name="中 \\ \"", model="m", base_url="http://localhost")],
                                      "global_model_id": "p", "translation_model_id": "p", "learning_model_id": "p",
                                      "task_parameters": {"guide": {"temperature": 0.45}}})
    both("PUT", "settings/asr-cache", json={"auto_cleanup_enabled": False})
    both("POST", "settings/asr-cache/cleanup")
    for kind in ("asr-cache", "model", "online-asr", "asr-search"):
        both("GET", "settings/" + kind)
    for root in [left, right]:
        assert (root / "subtitles/cache.srt").read_bytes() == b"text"
        assert not (root / "subtitles/cache.MP3").exists()
    def env(root):
        return sorted((root / ".env").read_text(encoding="utf8").replace(str(root).replace("\\", "\\\\"), "$ROOT").splitlines())
    # The Python writer rewrites every managed default. The Rust writer
    # persists the requested edits and their model compatibility keys.
    prefix = "COURSE_NAVIGATOR_"
    changed = {
        "ASR_SEARCH_ENABLED", "ASR_SEARCH_PROVIDER", "ASR_MIN_CONFIDENCE",
        "ONLINE_ASR_PROVIDER", "CUSTOM_ASR_MODEL", "CUSTOM_ASR_BASE_URL",
        "LLM_BASE_URL", "LLM_MODEL", "LLM_API_KEY", "MODEL_PROFILES",
        "GLOBAL_MODEL_ID", "TRANSLATION_MODEL_ID", "LEARNING_MODEL_ID", "ASR_MODEL_ID",
        "TASK_PARAMETERS", "ASR_CACHE_AUTO_CLEANUP_ENABLED",
    }
    expected = {prefix + key for key in changed} | {"# unmanaged", "OTHER"}
    assert env(right) == [line for line in env(left) if line.split("=", 1)[0] in expected]
    assert {line.split("=", 1)[0] for line in env(right)} == expected
    responses = [c.post("/api/import", json={"items": [course("b")], "message": " okay "}).json() for c in clients]
    ids = [v["items"][0].pop("instance_id") for v in responses]
    assert len(set(ids + ["b" * 32])) == 3
    assert responses[0] == responses[1]
    # The UUID is generated independently. Compare the literal bytes around that field.
    a, b = [(r / "items/b.json").read_bytes() for r in (left, right)]
    assert a != b and a.replace(ids[0].encode(), ids[1].encode()) == b
    assert CourseItem.model_validate_json(b).instance_id == ids[1]
    assert clients[1].get("/api/items/b").json()["instance_id"] == ids[1]


def test_large_request_and_validation(tmp_path, rust_client):
    left, right = seed(tmp_path)
    clients = python_client(left), rust_client(right)
    for method, path, payload, status in [
        ("PATCH", "items/a", {"title": ""}, 422),
        ("PATCH", "items/a", {"title": " "}, 400),
        ("PUT", "items/a/transcript", {"transcript": [{"start": -1, "end": "oops"}], "language": "bad-"}, 422),
        ("PUT", "items/a/transcript", {"transcript": [{"start": 1, "end": 0, "text": "x"}]}, 400),
        ("PUT", "settings/asr-search", {"min_confidence": 101, "provider": "invalid"}, 422),
        ("PUT", "settings/model", {"profiles": [{"id": 4}]}, 422),
        ("POST", "import", {"items": [{"title": "x", "source_url": "--version"}]}, 422),
        ("PUT", "items/a/transcript", {"transcript": [{"start": 0, "end": 1, "text": "x" * 2200000}]}, 200),
    ]:
        a, b = [c.request(method, "/api/" + path, json=payload) for c in clients]
        assert a.status_code == b.status_code == status
        assert a.json() == b.json()
    for raw in [b"", b"{bad", b"null", b'{"name" 1}', b'{"name":"foo",}', b'{"name": "abc}', b"{}x", b'{"x":true']:
        a, b = [c.put("/api/library-state", content=raw, headers={"Content-Type": "application/json"}) for c in clients]
        assert a.status_code == b.status_code == 422 and a.json() == b.json()


def test_range_and_spa(tmp_path, rust_client):
    root = tmp_path / "media"
    (root / "downloads").mkdir(parents=True)
    (root / "downloads/a.mp4").write_bytes(bytes(range(128)))
    (root / "index.html").write_text("spa")
    CourseLibrary(root).save(CourseItem(**course(), local_video_path="downloads/a.mp4"))
    clients = python_client(root), rust_client(root, dist=root)
    assert clients[1].get("/some/course").text == "spa"
    for value in ["", "bytes=2-8", "bytes=-3", "bytes=10-", "bytes=7-18, 2-4, 3-5", "bytes=1-4,5-8",
                  "bytes=20-3", "bad", "bytes=oops", "items=2-4", "bytes=128-", "bytes=-999"]:
        a, b = [c.get("/api/items/a/video", headers={"Range": value} if value else {}) for c in clients]
        assert a.status_code == b.status_code
        for h in ["content-range", "content-length", "accept-ranges", "last-modified", "etag", "content-type"]:
            assert (a.headers.get(h, "").split(";")[0] == b.headers.get(h, "").split(";")[0]), (value, h)
        def normalized(r):
            return re.sub(br"--[0-9a-f]{26}", b"--BOUNDARY", r.content)
        assert normalized(a) == normalized(b)
    for client in clients:
        assert client.get("/api/items/a/video", headers={"Range": "bytes=0-2", "If-Range": "stale"}).status_code == 200


def test_model_list_loopback(tmp_path, rust_client):
    seen = []

    class Local(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path.startswith("/fault/"):
                self.send_response(int(self.path.split("/")[2]))
                self.send_header("location", "/do-not-follow")
                self.end_headers()
                self.wfile.write(b"not json")
                return
            seen.append((self.path, "authorization" in self.headers, "x-api-key" in self.headers))
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b'{"data":[{"id":"b"},{"name":"A"},"A"]}')

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Local) as mock:
        t = threading.Thread(target=mock.serve_forever, daemon=True)
        t.start()
        try:
            clients = [python_client(tmp_path / "left"), rust_client()]
            for code in (200, 302, 401, 429, 503):
                target = f"http://127.0.0.1:{mock.server_port}/fault/{code}"
                py, rs = [c.post("/api/settings/models", json={"base_url": target}) for c in clients]
                assert py.status_code == rs.status_code == 400
                assert py.json() == rs.json()
            for c in clients:
                for kind in ["openai", "anthropic"]:
                    url = f"http://127.0.0.1:{mock.server_port}/anthropic"
                    profile = dict(id="x", name="x", base_url=url, model="x", provider_type=kind, api_key="fixture")
                    assert c.put("/api/settings/model", json=dict(profiles=[profile], learning_model_id="x",
                                 global_model_id="x", translation_model_id="x")).is_success
                    body = dict(provider_type=kind, profile_id="x", base_url=url)
                    assert c.post("/api/settings/models", json=body).json() == {"models": ["A", "b"]}
                    body["base_url"] += "/different"
                    assert c.post("/api/settings/models", json=body).status_code == 400
            assert seen == [("/anthropic/models", True, False), ("/anthropic/v1/models", False, True)] * 2
        finally:
            mock.shutdown()
            t.join()


def test_routes(tmp_path, rust_client):
    routes = json.loads((Path(__file__).parents[2] / "fixtures/0.1.9/routes.json").read_text())
    client = rust_client()
    assert len(routes) == 43
    for route in routes:
        path = re.sub(r"{[^}]+}", "unknown", route["path"])
        response = client.request(route["methods"][0], path)
        assert response.status_code in (200, 400, 404, 422), path
        if any(word in path for word in ("/study", "/translation-jobs", "/asr-correction-jobs")):
            assert response.status_code == 404 and response.json()["detail"]


@pytest.mark.skipif(not os.getenv("CN_COPIED_LIBRARY"), reason="requires a private ignored workspace copy")
def test_copied_library(tmp_path, rust_client):
    source = Path(os.environ["CN_COPIED_LIBRARY"]).resolve()
    assert source.is_relative_to((Path(__file__).parents[2] / "output").resolve())
    left, right = [Path(shutil.copytree(source, tmp_path / name)) for name in ("py", "rs")]
    paths = list((source / "items").glob("*.json"))
    legacy = {}
    for p in paths:
        payload = json.loads(p.read_bytes())
        if "instance_id" not in payload:
            legacy[p.stem] = payload["created_at"]

    def canonical(root, row):
        key = row["id"]
        if key in legacy:
            path = (root / "items" / f"{key}.json").resolve()
            expected = uuid.uuid5(uuid.NAMESPACE_URL, f"{path}:{legacy[key]}").hex
            if row["instance_id"] != expected:
                pytest.fail("private v5 mismatch", pytrace=False)
            return dict(row, instance_id="verified-v5")
        return row

    def compare(a, b, path_specific):
        def get(client, root, path):
            response = client.get("/api/" + path)
            if response.status_code != 200:
                pytest.fail("private read failed", pytrace=False)
            value = response.json()
            if path_specific:
                if isinstance(value, list):
                    return [canonical(root, row) for row in value]
                if path.startswith("items/"):
                    return canonical(root, value)
            return value
        for path in ["items", "library-summary", "library-state", "library-errors"] + [
                "items/" + p.stem for p in paths]:
            if get(a, left, path) != get(b, right, path):
                pytest.fail("private response mismatch: " + path.split("/")[0], pytrace=False)
        assert len(a.get("/api/library-summary").json()) == len(paths)

    compare(python_client(left), rust_client(right), True)
    for p in (left / "items").glob("*.json"):
        a, b = p.read_bytes(), (right / "items" / p.name).read_bytes()
        if p.stem in legacy and "instance_id" in json.loads(a):
            for data, root in [(a, left), (b, right)]:
                canonical(root, json.loads(data))
            a = a.replace(json.loads(a)["instance_id"].encode(), json.loads(b)["instance_id"].encode())
        if a != b:
            pytest.fail("private disk mismatch", pytrace=False)
    # Same absolute path, so we also require unmodified response JSON equality.
    shared = Path(shutil.copytree(source, tmp_path / "same"))
    compare(python_client(shared), rust_client(shared), False)

def test_http_edges(tmp_path, rust_client):
    clients = python_client(tmp_path / "py"), rust_client()
    for method, path, headers in [
        ("OPTIONS", "items", {"Origin": "http://localhost:15173", "Access-Control-Request-Method": "PATCH",
                              "Access-Control-Request-Headers": "x-test, content-type"}),
        ("OPTIONS", "health", {"Origin": "null", "Access-Control-Request-Method": "TRACE"}),
        ("GET", "health", {"Origin": "http://localhost:15173"}),
        ("POST", "cookies/text", {"Origin": "null"}),
        ("HEAD", "health", {}),
        ("HEAD", "items", {}),
        ("HEAD", "cookies/text", {}),
        ("POST", "items", {}),
        ("PUT", "items/a", {}),
        ("GET", "items/missing", {}),
    ]:
        a, b = [c.request(method, "/api/" + path, headers=headers) for c in clients]
        assert (a.status_code, a.content) == (b.status_code, b.content)
        for name in ["access-control-allow-methods", "access-control-allow-origin", "vary",
                     "access-control-allow-headers", "access-control-max-age", "allow"]:
            assert a.headers.get(name) == b.headers.get(name)


def test_cookie_disk(tmp_path, rust_client):
    left, right = tmp_path / "py", tmp_path / "rs"
    clients = python_client(left), rust_client(right)
    for value in ["Cookie: one=1; two=Z; one=1; Path=/", '{"name":"id","value":"1"}',
                  "#HttpOnly_.example.org\tTRUE\t/\tTRUE\t0\tsession\tdemo",
                  '{"cookies":[{"name":"demo","value":"一","secure":false,"expiry":123.6}]}']:
        for c in clients:
            assert c.post("/api/cookies/text", json={"text": value}).is_success
        assert (left / "cookies/manual.cookies.txt").read_bytes() == (right / "cookies/manual.cookies.txt").read_bytes()

def test_synthetic_library_structure(tmp_path, rust_client):
    """Match aggregate storage shapes only. This needs no real library."""
    source = tmp_path / "synthetic"
    (source / "items").mkdir(parents=True)
    (source / "downloads").mkdir()
    external = tmp_path / "linked.mp4"
    external.write_bytes(b"example")
    (source / "downloads/example.mp4").write_bytes(b"example")
    for i in range(11):
        key = f"sample-{i}"
        row = course(key)
        row.pop("instance_id")
        if i in [5, 6]:
            row["instance_id"] = f"{i:032x}"
        if i in [0, 1, 9]:
            row["transcript"] = []
        if i in [0, 1, 9, 10]:
            row["study"] = None
        if i < 4:
            row.update(video_source_type="external", source_url="external-video://" + key,
                       metadata=None, local_video_path=str(external))
        elif i == 8:
            row.update(video_source_type="workspace", local_video_path="downloads/example.mp4")
        else:
            row.update(video_source_type="remote")
        if i == 4:
            row["source_url"] = "https://learn.deeplearning.ai/courses/ai-example/lesson/123/intro-to-llm"
            row["collection_title"] = None
        if row["study"]:
            row["study"].update(beginner_focus=[], experienced_guidance=[])
        (source / "items" / (key + ".json")).write_text(json.dumps(row), encoding="utf8")

    roots = [Path(shutil.copytree(source, tmp_path / name)) for name in ("py", "rs")]
    clients = python_client(roots[0]), rust_client(roots[1])
    for path in ("items", "library-summary"):
        results = []
        for c, root in zip(clients, roots):
            rows = c.get("/api/" + path).json()
            assert len(rows) == 11
            for row in rows:
                fn = root / "items" / (row["id"] + ".json")
                original = json.loads(fn.read_bytes())
                if "instance_id" not in original:
                    expected = uuid.uuid5(uuid.NAMESPACE_URL, f"{fn.resolve()}:{row['created_at']}").hex
                    assert row.pop("instance_id") == expected
            results.append(rows)
        assert results[0] == results[1]
    for client in clients:
        assert client.get("/api/items/sample-0/video").content == b"example"
        assert client.get("/api/items/sample-8/video").content == b"example"
        assert client.delete("/api/items/sample-0").is_success and external.exists()
    for original in (source / "items").glob("*.json"):
        for root in roots:
            copy = root / "items" / original.name
            if original.stem == "sample-0":
                assert not copy.exists()
            else:
                assert copy.read_bytes() == original.read_bytes()
