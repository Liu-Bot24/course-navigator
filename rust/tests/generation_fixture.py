"""Cross-process adapters for injected 0.1.9 test doubles only.

Rust owns the HTTP handlers, snapshots, scheduler, draft publication and files.
A test replacing a Python generator supplies the same values and synchronization
on both sides. Tests patching only httpx run the entire Rust pipeline.
"""
import asyncio
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from socketserver import StreamRequestHandler, ThreadingTCPServer
import threading
from types import SimpleNamespace

import httpx
from fastapi.encoders import jsonable_encoder

from course_navigator import app, ai
from course_navigator.models import AsrCorrectionSearchConfig, VideoMetadata, TranscriptSegment

ORIGINALS = (httpx.get, httpx.AsyncClient.post, app.generate_study_material,
             app.regenerate_study_section, app.translate_transcript_material,
             app.suggest_asr_corrections, ai._generate_with_provider)


def injected(function):
    # A missed monkeypatch must never dispatch a model call from the fixture.
    if function in ORIGINALS:
        raise AssertionError("expected an injected offline callback")
    return function


class Transport(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def handle_request(self):
        url = self.headers["x-fixture-url"]
        headers = {k: self.headers[k] for k in ("Authorization", "x-api-key", "anthropic-version")
                   if k in self.headers}
        if self.command == "GET":
            response = injected(httpx.get)(url, headers=headers, timeout=30)
        else:
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            response = asyncio.run(injected(httpx.AsyncClient.post)(None, url, headers=headers, json=body))
        self.send_response(getattr(response, "status_code", 200))
        self.send_header("retry-after", "0")
        self.end_headers()
        self.wfile.write(response.content if isinstance(response, httpx.Response)
                         else json.dumps(response.json()).encode())

    do_GET = do_POST = handle_request


class Callback(StreamRequestHandler):
    def send(self, kind, payload=None):
        self.wfile.write(json.dumps([kind, jsonable_encoder(payload)]).encode() + b"\n")
        if kind not in ("result", "error"):
            return self.rfile.readline() == b"1\n"

    def handle(self):
        try:
            data = json.loads(self.rfile.readline())
            req = data["req"]
            lines = [TranscriptSegment(**v) for v in data["transcript"]]
            metadata = data["metadata"]
            kwargs = dict(title=data["title"], transcript=lines, output_language=req["output_language"],
                          progress=lambda *p: self.send("progress", p),
                          should_cancel=lambda: self.send("cancel"))
            if data["which"] == "correction":
                kwargs.update(provider=SimpleNamespace(model=data["model"]), context=data["context"],
                              min_confidence=req["min_confidence"] / 100,
                              search_config=AsrCorrectionSearchConfig(**req["search"]))
                value = injected(app.suggest_asr_corrections)(**kwargs)
                result = app._coerce_asr_suggestions(value, lines)
            else:
                kwargs.update(metadata=VideoMetadata(**metadata) if metadata else None,
                              partial_translation=lambda v: self.send("translated_transcript", v))
                if data["which"] == "translation":
                    result = injected(app.translate_transcript_material)(
                        **kwargs, title_translation=lambda v: self.send("translated_title", v),
                        context_summary_created=lambda v: self.send("context_summary", v))
                else:
                    function = app.generate_study_material
                    if req["section"] != "all":
                        function = app.regenerate_study_section
                    elif self.server.provider_failure:
                        function = ai._generate_with_provider
                    result = injected(function)(**kwargs, detail_level=req["detail_level"],
                                                partial_study=lambda v: self.send("partial_study", v))
            self.send("result", result)
        except ConnectionError:
            return
        except Exception as exc:
            if isinstance(exc, AssertionError):
                self.server.errors.append(exc)
            try:
                self.send("error", str(exc))
            except OSError:
                pass


def setup(request, name, values):
    def listen(server):
        thread = threading.Thread(target=server.serve_forever, args=(.01,), daemon=True)
        thread.start()

        def stop():
            server.shutdown()
            server.server_close()
            thread.join()
            assert not getattr(server, "errors", [])

        request.addfinalizer(stop)
        return server.server_address[1]

    if any(part in name for part in ("model_list", "endpoint_rules", "echo", "failed_translation")):
        values["http_port"] = listen(ThreadingHTTPServer(("127.0.0.1", 0), Transport))
    elif not any(part in name for part in ("without_a_model", "track_language", "matching_source", "inherit_video_language",
                                                "explicit_language", "keeps_known_track")):
        server = ThreadingTCPServer(("127.0.0.1", 0), Callback)
        server.errors = []
        server.provider_failure = "full_provider_failure" in name
        values["callback_port"] = listen(server)
    values.update(retained=app.MAX_RETAINED_JOBS, limit=app.MAX_ACTIVE_JOBS,
                  observe_write="partial_generation_writes" in name)
