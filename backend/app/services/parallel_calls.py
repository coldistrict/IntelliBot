"""Run several model calls at once while sharing one database session.

A session is not thread-safe. Each worker therefore holds a shared lock whenever it may
touch the session, and gives it up only while it waits for a provider's reply.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from contextvars import ContextVar, copy_context
from threading import Lock
from typing import TypeVar

ItemT = TypeVar("ItemT")
ResultT = TypeVar("ResultT")

MAX_PARALLEL_MODEL_CALLS = 6

_session_lock: ContextVar[Lock | None] = ContextVar("parallel_session_lock", default=None)


@contextmanager
def waiting_for_provider() -> Iterator[None]:
    """Let other workers use the session. Code inside this block must not touch it."""
    lock = _session_lock.get()
    if lock is None:
        yield
        return
    lock.release()
    try:
        yield
    finally:
        lock.acquire()


def map_parallel(
    function: Callable[[ItemT], ResultT], items: Iterable[ItemT]
) -> list[ResultT]:
    """Apply `function` to every item and return the results in the original order.

    The first error is raised once the calls already in flight have been recorded. Items
    that have not started by then are skipped.
    """
    lock = Lock()
    errors: list[Exception] = []
    results: dict[int, ResultT] = {}

    def run(index: int, item: ItemT) -> None:
        _session_lock.set(lock)
        with lock:
            if errors:
                return
            try:
                results[index] = function(item)
            except Exception as exc:
                errors.append(exc)

    with ThreadPoolExecutor(max_workers=MAX_PARALLEL_MODEL_CALLS) as executor:
        futures = [
            # Each worker needs the caller's context, which holds the current run's id.
            executor.submit(copy_context().run, run, index, item)
            for index, item in enumerate(items)
        ]
    for future in futures:
        future.result()
    if errors:
        raise errors[0]
    return [results[index] for index in range(len(futures))]
