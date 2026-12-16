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
