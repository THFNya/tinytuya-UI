"""Lazy, overlay-aware import of the tinytuya package."""

from __future__ import annotations

import os
import sys

_tinytuya = None
_import_error: str | None = None


def pylib_dir() -> str | None:
    path = os.environ.get("TINYTUYA_UI_PYLIB", "").strip()
    return path if path and os.path.isdir(path) else None


def get_tinytuya():
    """Import tinytuya, preferring a newer copy installed in the user's pylib overlay."""
    global _tinytuya, _import_error
    if _tinytuya is not None:
        return _tinytuya
    overlay = pylib_dir()
    if overlay and overlay not in sys.path[:1]:
        # The embedded Python runtime uses a ._pth file, which ignores PYTHONPATH.
        # Inserting the overlay here is what lets a GitHub update override the
        # bundled tinytuya package without touching the runtime directory.
        sys.path.insert(0, overlay)
    try:
        import tinytuya  # type: ignore

        _tinytuya = tinytuya
        _import_error = None
        return _tinytuya
    except Exception as exc:  # pragma: no cover - exercised only on broken installs
        _import_error = f"{type(exc).__name__}: {exc}"
        raise


def import_error() -> str | None:
    return _import_error
