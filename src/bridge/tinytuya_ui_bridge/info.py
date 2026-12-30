"""Bridge self-description used by the ping RPC."""

from __future__ import annotations

import os
import platform
import sys

from . import __version__
from .tinytuya_loader import get_tinytuya, import_error, pylib_dir


def ping(_params=None) -> dict:
    tinytuya = get_tinytuya()
    overlay = pylib_dir()
    module_file = os.path.abspath(getattr(tinytuya, "__file__", "") or "")
    overlay_norm = os.path.normcase(os.path.abspath(overlay)) if overlay else ""
    using_overlay = bool(overlay_norm and os.path.normcase(module_file).startswith(overlay_norm))
    return {
        "bridge_version": __version__,
        "python_version": platform.python_version(),
        "python_executable": sys.executable,
        "tinytuya_version": str(getattr(tinytuya, "__version__", "unknown")),
        "tinytuya_file": module_file,
        "tinytuya_overlay": using_overlay,
        "pylib": overlay or "",
        "runtime_dir": os.path.dirname(os.path.abspath(sys.executable)),
        "import_error": import_error(),
    }
