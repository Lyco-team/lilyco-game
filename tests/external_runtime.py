"""Exercise the external launch contract with an isolated process, not an emulator."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


def http(base, path, *, token=None, post=False):
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    if post:
        headers["Content-Type"] = "application/json"
    request = Request(base + path, data=b"null" if post else None, headers=headers)
    try:
        with urlopen(request, timeout=5) as response:
            return response.status, response.read()
    except HTTPError as error:
        return error.code, error.read()


def api(base, token, path, expected, *, post=False):
    code, response = http(base, path, token=token, post=post)
    assert code == expected, (path, code, response)
    return json.loads(response)


def run(binary):
    with tempfile.TemporaryDirectory(prefix="lgame-test-") as temp:
        root = Path(temp)
        game = root / "test title 游戏.bin"
        game.write_bytes(b"test game")
        engine = root / "engine"
        engine.mkdir()
        shim = engine / "runner"
        shim.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$LILYCO_GAME_SESSION/argv"\nexec sleep 60\n')
        shim.chmod(0o755)
        (engine / "lgame-engine.json").write_text(json.dumps({
            "name": "Process fixture", "executable": "runner", "kind": "external",
        }))
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        rapid = root / "Rapid.toml"
        template = Path(__file__).resolve().parents[1] / "config" / "Rapid.toml"
        rapid.write_text(template.read_text().replace("127.0.0.1:8428", f"127.0.0.1:{port}"))
        session = root / "session"
        config = root / "game.toml"
        game_arg = "{game}"
        config.write_text(f'''
session = "{session}"
rapid = "{rapid}"
[game]
source = "{game}"
engine = "{engine}"
arguments = ["--file", "{game_arg}"]
[limits]
start_timeout_ms = 2500
input_timeout_ms = 2500
hold_frames = 1
max_steps = 1
''')
        proc = subprocess.Popen(
            [binary, "--native", "--dashboard"], env={**os.environ, "LGAME_CONFIG": str(config)},
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        )
        token = None
        try:
            for _ in range(50):
                if proc.poll() is not None:
                    raise AssertionError(proc.stderr.read().decode())
                try:
                    if http(base, "/")[0] == 200:
                        break
                except URLError:
                    pass
                time.sleep(.1)
            else:
                raise AssertionError("Dashboard failed to start")
            assert http(base, "/api/game/runtime")[0] == 401
            token = json.loads((session / "api-token.json").read_text())
            runtime = api(base, token, "/api/game/runtime", 200)
            assert runtime["format"] == "external", runtime
            assert runtime["version"] is None and runtime["capabilities"]["native_window"]
            assert not any(runtime["capabilities"][key] for key in ("web_audio", "web_video", "web_input", "semantic"))
            assert http(base, "/api/live", token=token)[0] == 404
            assert http(base, "/live-frame")[0] == 404
            assert api(base, token, "/api/data", 200) == []
            api(base, token, "/api/status", 422)

            launch = api(base, token, "/api/launch", 200, post=True)
            assert launch["pid"] > 0 and launch["semantic_version"] == 0
            assert (session / "argv").read_text().splitlines() == ["--file", str(game)]
            assert game.read_bytes() == b"test game"
            assert not (session / "game").exists() and not (session / "bridge.rb").exists()
            assert api(base, token, "/api/status", 200)["pid"] == launch["pid"]
            assert api(base, token, "/api/launch", 200, post=True)["pid"] == launch["pid"]
            api(base, token, "/api/game/observe", 422)
            api(base, token, "/api/capture", 422, post=True)
            assert api(base, token, "/api/stop", 200, post=True)["pid"] == launch["pid"]
            api(base, token, "/api/status", 422)
            again = api(base, token, "/api/launch", 200, post=True)
            assert again["pid"] != launch["pid"]
            api(base, token, "/api/stop", 200, post=True)
            print("External process, argument, permission, capability and lifecycle checks passed.")
        finally:
            if token and proc.poll() is None:
                http(base, "/api/stop", token=token, post=True)
            proc.terminate()
            proc.communicate(timeout=10)


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()))
