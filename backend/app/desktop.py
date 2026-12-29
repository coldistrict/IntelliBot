"""Run the app for the Mac window, and stop when the window goes away."""

import os
import signal
import sys
from threading import Thread

import uvicorn


def _stop_with_window() -> None:
    # The window holds the other end of this pipe. It closes on quit, and also on a crash.
    sys.stdin.buffer.read()
    os.kill(os.getpid(), signal.SIGTERM)


if __name__ == "__main__":
    Thread(target=_stop_with_window, daemon=True).start()
    uvicorn.run("app.main:app", host="127.0.0.1", port=int(sys.argv[1]))
