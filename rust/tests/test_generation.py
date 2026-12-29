"""Record the Python wire protocol, then replay those exact bytes on Rust."""
import difflib
import gzip
import json
import gzip
import zlib
import os
import re
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import httpx
import pytest

from course_navigator.library import CourseLibrary
from course_navigator.models import CourseItem
from test_diff import course, python_client

CASES = "fast standard detailed faithful zh anthropic long excerpt clipped gaps invalid retry missing echo same cancel changed layers cache corrupt asr firecrawl tavily asr_repair timeout adaptive zh_reuse translation_json asr_changed search_cancel search_error invalid_layer asr_long outline_strings guide_values layered_encoding".split()
CASES += ["guide_missing", "outline_retry", "outline_preserve", "recap_quotes", "recap_cut",
          "recap_shortened", "caption_groups", "outline_evidence"]


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def seed(root, case):
    item = course()
    n = {"asr_long": 241, "long": 100, "excerpt": 72, "clipped": 1, "gaps": 10, "adaptive": 6}.get(case, 3)
    chinese = case in ("same", "zh", "zh_reuse")
    text = "今天介绍课程" if chinese else "A course on Pyton"
    if case == "excerpt":
        text *= 16
    if case == "clipped":
        text *= 480
    item.update(title="课程导航" if chinese else "Programming 😀", study=None,
                transcript_language="ai-zh-Hans" if chinese else "en",
                transcript=[dict(start=60*i, end=60*(i+1), text=f"{text} {i}") for i in range(n)])
    if case == "caption_groups":
        item["transcript"] = [dict(start=a, end=b, text=t) for a, b, t in (
            (0, 5, "First point."), (0, 70, "It is"), (69.9, 82, "fine. But, only once."),
            (82, 120, "A new topic."), (120, 120, "End."))]
    item["metadata"].update(duration=n*60, description="A  short \n description", subtitles=["en", "zh"])
    CourseLibrary(root).save(CourseItem(**item))


def configure(client, base, case):
    provider = "anthropic" if case == "anthropic" else "openai"
    url = base + ("/anthropic" if provider == "anthropic" else "/v1/chat/completions")
    window = 4096 if case in ("excerpt", "clipped", "long") else 128000
    profiles = [dict(id=k, name=k, model=k, provider_type=provider, api_key="synthetic",
                     base_url=url, context_window=window, max_tokens=5800)
                for k in ["global", "translate", "learn", "asr"]]
    settings = dict(profiles=profiles, global_model_id="global", translation_model_id="translate",
                    learning_model_id="learn", asr_model_id="asr", study_detail_level="standard",
                    task_parameters={"outline": dict(temperature=0.0, max_tokens=7000)})
    assert client.put("/api/settings/model", json=settings).is_success


def answer(case, system, user, first):
    if system.startswith("Create"):
        return "{oops" if case in ("invalid", "corrupt") else {"summary": "Course summary"}
    if system.startswith("You repair malformed JSON for") and case in ("recap_quotes", "recap_shortened"):
        assert "课堂举了" in user and "Transcript lines:" not in user
        return {"high_fidelity_text": "课堂举了“例子”。" if case == "recap_quotes" else "课堂"}
    if system.startswith("You repair malformed JSON for") and case == "translation_json":
        return {"translated_transcript": [dict(start=i*60, end=(i+1)*60, text="修复译文") for i in range(3)]}
    if system.startswith("You repair malformed JSON for"):
        return "{oops" if case == "corrupt" else {"summary": "Repaired"}
    if system.startswith("Translate the course"):
        return {"translated_title": "课程译名"}
    if system.startswith("Output"):
        if case == "guide_values":
            return {"beginner_focus": [7, 2.5, True, None, {"k": "v"}, [1, False], "  原文  ", " "],
                    "experienced_guidance": ["进阶"]}
        if case == "guide_missing":
            return dict(one_line="导览", beginner_focus=["导言"], prerequisites=["基础"])
        return dict(one_line="导览", beginner_focus=["导言"], experienced_guidance=["进阶"],
                    prerequisites=["基础"] if first else [])
    if system.startswith("Verify"):
        return {"already_target_language": [True for _ in json.loads(user)]}
    if system.startswith("Translate video"):
        lines = re.findall(r"^\[([\d.]+)-([\d.]+)\] (.*)$", user, re.M)
        items = [dict(start=float(a), end=float(b), text=t if case == "echo" else f"字幕 {a}")
                 for a, b, t in lines]
        if case == "missing" and first:
            items.pop(1)
        if case == "translation_json" and first:
            return '{"translated_transcript":'
        return dict(translated_transcript=items)
    if system.startswith("Segment"):
        if case == "caption_groups":
            return {"blocks": [{"start": 0, "end": 70}, {"start": 69.9, "end": 120}]}
        end = {"long": 6000, "gaps": 600}.get(case, 180)
        if case == "adaptive":
            return {"blocks": [{"start": 0, "end": 180}, {"start": 180, "end": 360}]}
        if case == "gaps":
            if first:
                return {"blocks": [{"start": 0, "end": 10}]}
            return {"blocks": [{"start": 5, "end": 120}, {"start": 240, "end": 420},
                               {"start": 360, "end": 600}]}
        return {"blocks": [{"start": 0, "end": end, "title": "课程", "summary": "概览"}]}
    if system.startswith("Extract"):
        return dict(title="Topic", summary="Lesson", priority="focus",
                    key_points=[dict(text="Point", evidence="一")], terms=["Python"],
                    open_questions=["Editorial question?"] if case == "faithful" else [])
    if system.startswith("Translate only"):
        return dict(title="主题", summary="摘要", key_points=["要点"])
    if system.startswith("Write the interpretation"):
        return dict(detailed_notes="解读")
    if system.startswith("Write the high"):
        if case in ("recap_quotes", "recap_shortened"):
            return '{"high_fidelity_text":"课堂举了"例子"。"}'
        return dict(high_fidelity_text=[] if case == "invalid_layer" else "详解")
    if system.startswith("Build"):
        if (case == "outline_retry" and first) or (case == "outline_preserve" and not first):
            return {"outline": []}
        if case == "outline_evidence":
            def part(key, n=None, children=()):
                node = dict(id=f"block-1-{key}", start=0, end=180, title=key, summary="S", children=children)
                if n:
                    node.update(cue=n, quote=f"Pyton {n - 1}")
                return node
            return {"outline": [part("top", children=[part("one", 2, [part("two", 3)]), part("three")])]}
        if case == "outline_strings":
            return {"outline": [dict(id="parent", start="1", end="2", title="标题", summary="小结",
                                     children=[dict(id="block-1", start="12.5", end="13.5", title="子节", summary="概述"),
                                               dict(id="leaf", start="21.5", end="9_9.75", title="子节", summary="概述")])]}
        return {"outline": [dict(id="block-1", start=1, end=2, title="标题", summary="小结")]}
    if system.startswith("You are an ASR candidate") or system.startswith("You repair malformed JSON."):
        if case == "asr_repair" and first and system.startswith("You are"):
            return "{bad"
        return {"c": [dict(i=0, f="Pyton", t="Python", k="term", r="spelling", c=.9,
                           q=["Python", "Ｐｙｔｈｏｎ"], p=1)]}
    if system.startswith("You synthesize"):
        return {"background": [dict(topic="Python", summary="Language", confidence=92,
                                    aliases=["PY", "py"])]}
    if system.startswith("You are an ASR correction"):
        return {"patches": [dict(segment_index=0, original_text="Pyton", corrected_text="Python",
                                 confidence=91, reason="Spelling")]}
    raise AssertionError(system[:80])


class Tape:
    def __init__(self, case, recording=None):
        self.case = case
        self.recording = recording
        self.pending = list(recording or [])
        self.seen = []
        self.errors = []
        self.lock = threading.Lock()
        self.arrived = threading.Event()
        self.release = threading.Event()
        self.counts = {}

    def request(self, path, headers, wire):
        data = json.loads(wire)
        key = dict(path=path, headers={k.lower(): v for k, v in headers.items() if k.lower() != "host"},
                   body=wire.decode())
        if self.recording is not None:
            # Serial calls must arrive in order. Only chunk and block workers
            # may exchange positions, within their respective phases.
            def phase(req):
                body = json.loads(req["body"])
                if "messages" not in body:
                    return None
                prompt = body.get("system") or body["messages"][0]["content"]
                if prompt.startswith("Translate video"):
                    return "chunks"
                if prompt.startswith(("Extract", "Translate only", "Write the")):
                    return "blocks"
                return None
            parallel = phase(key)
            for i, row in enumerate(self.pending):
                if i and (not parallel or phase(row["request"]) != parallel):
                    break
                if not i and parallel and phase(row["request"]) != parallel:
                    break
                if row["request"] == key:
                    self.seen.append(self.pending.pop(i))
                    return row
            match = next((r["request"] for r in self.pending if r["request"]["path"] == path), {})
            diff = list(difflib.unified_diff(encode(match).split("\\n"), encode(key).split("\\n"), n=0))
            self.errors.append(str(diff[:10])[:1200])
            return dict(status=400, response="{}")
        if path.endswith("/search"):
            row = dict(request=key, response=encode(dict(results=[dict(title="Language", link="local",
                                                                      content="Python")])), status=503 if self.case == "search_error" else 200,
                       hold=self.case == "search_cancel")
            self.seen.append(row)
            return row
        system = data.get("system") or data["messages"][0]["content"]
        user = data["messages"][-1]["content"]
        count = self.counts.get(system[:15], 0)
        self.counts[system[:15]] = count + 1
        payload = answer(self.case, system, user, not count)
        value = payload if isinstance(payload, str) else encode(payload)
        if "system" in data:
            response = {"content": [{"type": "thinking"}, {"type": "text", "text": value}]}
        else:
            response = {"choices": [{"message": {"content": value}}]}
            if self.case == "recap_cut" and system.startswith("Write the high"):
                response["choices"][0]["finish_reason"] = "MAX_TOKENS"
        status = 200
        if self.case == "retry" and system.startswith("Create"):
            status = [429, 503, 200][count]
        hold = self.case in ("cancel", "changed") and system.startswith("Segment")
        if self.case == "adaptive" and system.startswith("Write the interpretation") and count == 0:
            status = 503
        hold |= self.case == "asr_changed" and system.startswith("You are an ASR correction")
        row = dict(request=key, status=status, response=encode(response), hold=hold,
                   slow=self.case == "timeout" and system.startswith("Create") and not count)
        self.seen.append(row)
        return row


@contextmanager
def mock(tape):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            wire = self.rfile.read(int(self.headers["content-length"]))
            with tape.lock:
                row = tape.request(self.path, self.headers, wire)
            if row.get("slow"):
                time.sleep(.65)
            if row.get("hold"):
                tape.arrived.set()
                tape.release.wait(15)
            self.send_response(row["status"])
            self.send_header("content-type", "application/json")
            if row["status"] != 200:
                self.send_header("retry-after", "0")
            body = row["response"].encode()
            if tape.case == "layered_encoding":
                self.send_header("content-encoding", "GZip, Identity")
                self.send_header("content-encoding", " DeFLate ")
                body = zlib.compress(gzip.compress(body))
            self.end_headers()
            try:
                self.wfile.write(body)
            except OSError:
                pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, args=(.025,), daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            tape.release.set()
            server.shutdown()
            thread.join()


def run(client, case, tape, file):
    level = case if case in ("fast", "standard", "detailed", "faithful") else "standard"
    lang = "en" if case == "zh" else "zh-CN"
    endpoint = "translation-jobs" if case in ("echo", "missing", "same") else "study-jobs"
    asr = case in ("asr", "asr_long", "firecrawl", "tavily", "asr_repair", "asr_changed", "search_cancel", "search_error")
    if asr:
        endpoint = "asr-correction-jobs"
    if case in ("layers", "cache"):
        endpoint = "study"
    sections = {"layers": ["all", "guide", "outline", "detailed", "high"],
                "outline_retry": ["all", "outline"], "outline_preserve": ["all", "all"],
                "cache": ["all", "all"]}.get(case, ["all"])
    for attempt, section in enumerate(sections):
        previous = file.read_bytes()
        before_calls = len(tape.seen)
        body = dict(output_language=lang, detail_level=level, section=section)
        if asr:
            body = dict(user_context="  Test reference ", output_language=lang)
            if case in ("firecrawl", "tavily", "search_cancel", "search_error"):
                body["search"] = dict(enabled=True, provider="tavily" if case == "tavily" else "firecrawl", result_limit=3)
        result = client.post("/api/items/a/" + endpoint, json=body)
        assert not tape.errors, tape.errors[0] if tape.errors else ""
        assert result.is_success, result.text[:400]
        if endpoint == "study":
            assert result.json()["learning_complete"]
            continue
        job = "/api/jobs/" + result.json()["job_id"]
        if case in ("search_cancel", "asr_changed"):
            assert tape.arrived.wait(6), tape.errors[:1]
            if case == "search_cancel":
                assert client.post(job + "/cancel").is_success
            else:
                assert client.patch("/api/items/a", json=dict(title="Changed")).is_success
            tape.release.set()
        if case in ("cancel", "changed"):
            assert tape.arrived.wait(6), tape.errors[:1]
            assert not json.loads(file.read_bytes())["study"]
            assert client.get("/api/items/a").json()["study"]["one_line"] == "导览"
            assert client.get("/api/items").json()[0]["study"]["one_line"] == "导览"
            assert client.get("/api/library-summary").json()[0]["translated_title"] == "课程译名"
            if case == "cancel":
                assert client.post(job + "/cancel").is_success
            else:
                assert client.patch("/api/items/a", json=dict(title="Changed")).is_success
            tape.release.set()
        for _ in range(1500):
            result = client.get(job).json()
            if result["status"] in ("failed", "succeeded", "cancelled"):
                break
            time.sleep(.015)
        assert not tape.errors, tape.errors[:1]
        expect = {"invalid_layer": "failed", "search_error": "failed", "search_cancel": "cancelled", "asr_changed": "failed", "cancel": "cancelled", "changed": "failed", "corrupt": "failed"}.get(case, "succeeded")
        if case in ("recap_cut", "guide_missing", "recap_shortened") or (case == "outline_preserve" and attempt):
            assert result["status"] == "failed" and file.read_bytes() == previous, result
            tape.failure = result["error"]
            continue
        assert result["status"] == expect, result
        if case == "outline_retry":
            saved = json.loads(file.read_bytes())["study"]
            assert saved["learning_complete"] == bool(attempt)
            assert saved["outline_pending"] == (not attempt)
            assert saved["high_fidelity_text"] and saved["detailed_notes"]
            if not attempt:
                assert result["phase"] == "partial" and "大纲未生成" in result["message"]
            else:
                assert len(tape.seen) == before_calls + 1
                assert saved["high_fidelity_text"] == json.loads(previous)["study"]["high_fidelity_text"]
        if case == "outline_evidence":
            children = json.loads(file.read_bytes())["study"]["outline"][0]["children"]
            assert [children[0]["start"], children[0]["children"][0]["start"], children[1]["start"]] == [60,120,120]
        if expect != "succeeded":
            if result["error"]:
                tape.failure = re.sub(r"127\.0\.0\.1:\d+", "127.0.0.1:PORT", result["error"])
            assert not client.get("/api/items/a").json()["study"]
    if asr and expect != "succeeded":
        assert client.get("/api/asr-correction-jobs/" + result["job_id"] + "/result").status_code == 404
        return json.loads(file.read_bytes())
    if asr:
        result = client.get("/api/asr-correction-jobs/" + result["job_id"] + "/result").json()
        assert result["suggestions"][0]["corrected_text"] == "Python"
        del result["generated_at"], result["job_id"]
        return [result, json.loads(file.read_bytes())]
    return json.loads(file.read_bytes())


@pytest.mark.parametrize("case", CASES)
def test_record_replay(case, tmp_path, rust_client, monkeypatch):
    monkeypatch.setenv("COURSE_NAVIGATOR_LLM_RETRY_ATTEMPTS", "3")
    monkeypatch.setenv("COURSE_NAVIGATOR_LEARNING_BLOCK_WORKERS", "3")
    if case == "timeout":
        monkeypatch.setattr("course_navigator.ai._llm_http_timeout", lambda _: httpx.Timeout(.25))
    if case == "adaptive":
        monkeypatch.setenv("COURSE_NAVIGATOR_LLM_RETRY_ATTEMPTS", "1")
    recording = None
    for side in ("python", "rust"):
        root = tmp_path / side
        seed(root, case)
        tape = Tape(case, recording)
        with mock(tape) as base:
            if case == "tavily":
                monkeypatch.setattr("course_navigator.asr.search_endpoint", lambda *_: base + "/search")
            directory = root / ".runner"
            directory.mkdir()
            (directory / "scenario.json").write_text(encode(dict(short_read=case == "timeout",
                search_port=int(base.split(":")[-1]))), encoding="utf8")
            client = python_client(root) if side == "python" else rust_client(root, fake=directory)
            configure(client, base, case)
            if case in ("firecrawl", "tavily", "search_cancel", "search_error"):
                config = {"tavily" if case == "tavily" else "firecrawl": dict(base_url=base, api_key="synthetic")}
                assert client.put("/api/settings/asr-search", json=config).is_success
            disk = run(client, case, tape, root / "items/a.json")
        if side == "python":
            path = tmp_path / "tape.json"
            path.write_text(encode(tape.seen), encoding="utf8")
            recording = json.loads(path.read_bytes())
            assert bool(recording) == (case != "same")
            if case == "faithful":
                # Wire equality alone cannot detect an accidental edit to a
                # shared template. Check the promises made to learners, too.
                messages = [json.loads(row["request"]["body"])["messages"] for row in recording]
                pairs = [(a["content"], b["content"]) for a, b in messages]
                guide, = [system for system, _ in pairs if system.startswith("Output")]
                assert all(t in guide for t in ("beginner_focus", "experienced_guidance", "optional intermediate check"))
                assert "comparing suppliers" not in guide
                recaps = [(system, user) for system, user in pairs if system.startswith("Write the high")]
                assert len(recaps) == len(disk["study"]["time_map"]) > 0
                assert any("Editorial question?" in u for s, u in pairs if s.startswith("Write the interpretation"))
                for system, user in recaps:
                    assert all(t in system for t in ("in third person", "Read every line", '"### "',
                                                      "Leave brief, continuous passages unheaded",
                                                      "Never infer gender", "without guessing a brand",
                                                      "Report checks for understanding as questions"))
                    assert "No editorial headings" not in system and "Editorial question?" not in user
                    assert "Never infer the instructor's gender" in user
                    assert "Retell spoken exchanges in the exact order" in user
                assert not any(s.startswith("Suggest internal reading headings") for s, _ in pairs)
            if case in ("timeout", "adaptive", "retry", "search_error"):
                assert [r["status"] for r in recording if r["status"] != 200] == {
                    "timeout": [], "adaptive": [503], "retry": [429, 503], "search_error": [503]}[case]
            if case == "timeout":
                assert recording[0]["slow"] and recording[0]["request"] == recording[1]["request"]
            if case == "adaptive":
                assert len([r for r in recording if "Write the high-fidelity" in r["request"]["body"]]) == 2
            if case in ("excerpt", "clipped"):
                assert "Transcript excerpt" in recording[0]["request"]["body"]
                assert ("cut to fit" in recording[0]["request"]["body"]) == (case == "clipped")
            expected = disk
            failure = getattr(tape, "failure", None)
            if output := os.getenv("CN_RECORD_DIR"):
                Path(output, case + ".json.gz").write_bytes(gzip.compress(path.read_bytes(), mtime=0))
        else:
            assert not tape.errors, tape.errors[:1]
            assert not tape.pending, len(tape.pending)
            assert disk == expected
            assert getattr(tape, "failure", None) == failure
            assert (root / "items/a.json").read_bytes() == (tmp_path / "python/items/a.json").read_bytes()
