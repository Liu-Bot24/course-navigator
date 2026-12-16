import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread


def test_process_settings_precede_dotenv_and_stay_off_disk(rust_client, tmp_path):
    config = tmp_path / "test-settings.env"
    original = (
        "COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER=openai\n"
        "COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT=3\n"
        "OPENAI_API_KEY=file-0000-demo\n"
        "OTHER_FIXTURE=keep\n"
    )
    config.write_text(original, encoding="utf8")
    client = rust_client(env_path=config, extra_env={
        "OPENAI_API_KEY": "proc-0000-only",
        "COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT": "7",
    })
    assert client.get("/api/settings/asr-search").json()["result_limit"] == 7
    key = client.get("/api/settings/online-asr").json()["openai"]["api_key_preview"]
    assert key.startswith("proc")
    client.put("/api/settings/asr-cache", json={"auto_cleanup_enabled": False}).raise_for_status()
    assert config.read_text(encoding="utf8") == (
        original + 'COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED="false"\n'
    )


def test_model_role_edit_does_not_copy_process_profiles(rust_client, tmp_path):
    fixture = [{"id": "process", "name": "Process model", "base_url": "https://example.invalid/v1",
                "model": "fixture", "api_key": "process-only-key"}]
    config = tmp_path / "test-settings.env"
    config.write_text("OTHER_FIXTURE=keep\n", encoding="utf8")
    client = rust_client(env_path=config, extra_env={
        "COURSE_NAVIGATOR_MODEL_PROFILES": json.dumps(fixture),
        **{f"COURSE_NAVIGATOR_{role}_MODEL_ID": "process"
           for role in ("TRANSLATION", "LEARNING", "GLOBAL", "ASR")},
    })
    profile = {key: value for key, value in fixture[0].items() if key != "api_key"}
    client.put("/api/settings/model", json={
        "profiles": [profile], "translation_model_id": "process", "learning_model_id": "process",
        "global_model_id": "process", "asr_model_id": "process", "study_detail_level": "fast",
    }).raise_for_status()
    assert config.read_text(encoding="utf8") == (
        'OTHER_FIXTURE=keep\nCOURSE_NAVIGATOR_STUDY_DETAIL_LEVEL="fast"\n'
    )


def test_model_requests_use_dotenv_proxy_and_no_proxy(rust_client, tmp_path):
    class Endpoint(BaseHTTPRequestHandler):
        def do_GET(self):
            name = "proxy" if self.path.startswith("http://") else "direct"
            data = json.dumps({"data": [{"id": name}]}).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    with ThreadingHTTPServer(("127.0.0.1", 0), Endpoint) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            url = f"http://127.0.0.1:{server.server_port}"
            extra = dict.fromkeys(
                name for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")
                for name in (key, key.lower())
            )
            config = tmp_path / "proxy-settings.env"
            config.write_text(f"http_proxy={url}\nno_proxy=localhost\n", encoding="utf8")
            client = rust_client(env_path=config, extra_env=extra)

            def models(base):
                response = client.post("/api/settings/models", json={
                    "provider_type": "openai", "base_url": base, "api_key": "fixture",
                })
                response.raise_for_status()
                return response.json()["models"]

            assert models(url) == ["proxy"]
            assert models(url.replace("127.0.0.1", "localhost")) == ["direct"]
        finally:
            server.shutdown()
            worker.join()


def test_process_settings_take_effect_again_only_at_startup(rust_client, tmp_path, monkeypatch):
    import os
    from dotenv import dotenv_values
    from fastapi.testclient import TestClient
    from course_navigator import config
    from course_navigator.app import create_app
    from test_app import FakeRunner

    process = {
        "FIRECRAWL_API_URL": "https://process-firecrawl.invalid",
        "OPENAI_API_KEY": "proc-fixture-key",
        "COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT": "7",
        "COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER": "openai",
    }
    stages = []
    for backend in ("python", "rust"):
        root = tmp_path / backend
        root.mkdir()
        env_path = root / "fixture.env"
        env_path.write_text("COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT=3\n", encoding="utf8")

        def start():
            if backend == "rust":
                return rust_client(root, env_path=env_path, extra_env=process)
            # Restore the pre-start environment, just as a restarted service gets a fresh process.
            with monkeypatch.context() as patch:
                for key, value in process.items():
                    patch.setenv(key, value)
                patch.setattr(config, "default_env_path", lambda: env_path)
                for key in dotenv_values(env_path, interpolate=False):
                    if key not in os.environ:
                        # Track variables load_dotenv will add so teardown removes them.
                        patch.setenv(key, "")
                        patch.delenv(key)
                settings = config.load_settings()
            return TestClient(
                create_app(data_dir=root, workspace_dir=root, settings=settings,
                           env_path=env_path, runner=FakeRunner(), web_dist_dir=None),
                base_url="http://127.0.0.1",
            )

        def state(client):
            search = client.get("/api/settings/asr-search").json()
            online = client.get("/api/settings/online-asr").json()
            return (search["firecrawl"]["base_url"], search["result_limit"], online["openai"]["api_key_preview"])

        client = start()
        before = state(client)
        client.put("/api/settings/asr-search", json={
            "enabled": True, "firecrawl": {"base_url": None}, "result_limit": 4,
        }).raise_for_status()
        partial = state(client)
        client.put("/api/settings/online-asr", json={
            "openai": {"api_key": "save-fixture-key"},
        }).raise_for_status()
        saved = state(client)
        restarted = state(start())
        stages.append((before, partial, saved, restarted))

    assert stages[0] == stages[1]
    assert stages[0] == (
        (process["FIRECRAWL_API_URL"], 7, "proc********-key"),
        (None, 4, "proc********-key"),
        (None, 4, "save********-key"),
        (process["FIRECRAWL_API_URL"], 7, "save********-key"),
    )
