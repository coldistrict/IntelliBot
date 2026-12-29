import os
import subprocess
import sys

from app.config.settings import ROOT_DIR


def test_server_stops_when_the_window_goes_away(tmp_path):
    environment = {
        **os.environ,
        "DATABASE_URL": f"sqlite:///{tmp_path / 'empty.db'}",
        "OUTCOME_REFRESH_ENABLED": "false",
    }
    server = subprocess.Popen(
        [sys.executable, "-m", "app.desktop", "0"],
        cwd=ROOT_DIR / "backend",
        env=environment,
        stdin=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        assert any("Uvicorn running" in line for line in server.stderr)
        assert server.poll() is None
        _, rest = server.communicate(timeout=10)  # Closes the pipe, as a quit or a crash does.
        assert "Application shutdown complete" in rest
    finally:
        server.kill()
