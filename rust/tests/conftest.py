"""Windows and Unix subprocess fixture. No default user directories or credentials."""
import os
import subprocess
import sys
from contextlib import ExitStack
from pathlib import Path
from queue import Queue
from threading import Thread

import httpx
import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "backend" / "tests"))


SETTINGS_ENV_KEYS = {
    "OPENAI_API_KEY", "GROQ_API_KEY", "XAI_API_KEY", "TAVILY_API_KEY",
    "FIRECRAWL_API_KEY", "FIRECRAWL_API_URL",
    "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "REQUEST_METHOD",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "SSLKEYLOGFILE", "PYTHON_DOTENV_DISABLED",
}


@pytest.fixture(autouse=True)
def isolated_settings_environment(monkeypatch):
    # Python runs in this process. Rust inherits the same baseline from
    # rust_client, after any explicit per-test environment has been applied.
    for key in list(os.environ):
        name = key.upper()
        if name.startswith("COURSE_NAVIGATOR_") or name in SETTINGS_ENV_KEYS:
            monkeypatch.delenv(key)


@pytest.fixture(scope="session")
def binary():
    if path := os.environ.get("CN_TEST_SERVER"):
        return Path(path).resolve(strict=True)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", ROOT / "rust/Cargo.toml",
                    "-p", "navigator-server","--features","test-runner"], check=True)
    return Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "rust/target")) / "debug" / (
        "navigator-server.exe" if os.name == "nt" else "navigator-server")


def stop(process):
    process.stdin.close()
    try:
        assert process.wait(timeout=8) == 0
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        process.stdout.close()


@pytest.fixture
def rust_client(binary, tmp_path):
    with ExitStack() as stack:
        def start(workspace=None, *, data=None, env_path=None, dist=None, host="127.0.0.1", port=15173, fake=None, extra_env=None):
            workspace = workspace or tmp_path / "workspace"
            cmd = [binary, "--stop-on-eof", "--workspace", workspace, "--data", data or workspace,
                   "--web-host", host, "--web-port", str(port), "--dist", dist or tmp_path / "no-dist"]
            if env_path:
                cmd += ["--env", env_path]
            env = os.environ.copy()
            env.pop("CN_FAKE", None)
            for key, value in (extra_env or {}).items():
                if value is None:
                    env.pop(key, None)
                else:
                    env[key] = value
            if fake:
                cmd.append("--require-test-runner")
                env["CN_FAKE"] = str(fake)
            process = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=ROOT, env=env)
            stack.callback(stop, process)
            ready = Queue()
            Thread(target=lambda: ready.put(process.stdout.readline()), daemon=True).start()
            url = ready.get(timeout=30).decode().strip()
            assert url.startswith("http://127.0.0.1:")
            client = httpx.Client(base_url=url, headers={"host": "127.0.0.1"},
                                  trust_env=False, timeout=30, follow_redirects=True)
            stack.callback(client.close)
            with httpx.Client(base_url=url, trust_env=False) as probe:
                assert probe.get("/api/health").is_success
            return client
        yield start
