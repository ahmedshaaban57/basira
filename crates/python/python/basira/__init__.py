"""Basira: a fast, read-only first look at any file. It never runs the file."""

import json as _json
import os as _os
from typing import Any, Optional, Union

from ._native import analyze_file_json as _analyze_file_json
from ._native import blueprint_json as _blueprint_json
from ._native import compare_json as _compare_json
from ._native import tlsh_distance
from ._native import tool_status_json as _tool_status_json
from ._native import version

__all__ = ["analyze_file", "blueprint", "compare", "tlsh_distance", "tool_status", "version"]
__version__ = version()


def analyze_file(
    path: Union[str, "_os.PathLike[str]"], options: Optional[dict[str, Any]] = None
) -> dict[str, Any]:
    """Study one file and return the report as a dictionary.

    Options, all optional:
      deep    True also runs the slow tools (FLOSS, REA with Ghidra, Kuna)
      tools   False skips every outside tool
      rules   list of YARA rule folders, instead of the ones in the settings file
      config  path of another settings file

    Raises OSError (for example FileNotFoundError) when the file can't be read,
    and ValueError when an option or the settings file has a mistake.
    """
    return _json.loads(_analyze_file_json(path, _options(options)))


def blueprint(
    path: Union[str, "_os.PathLike[str]"], options: Optional[dict[str, Any]] = None
) -> dict[str, Any]:
    """Describe how an app is built: a file, or the folder of an installed app.

    Takes the same options as ``analyze_file``, and ``about``: what the app is
    for, in your own words. ``prompt`` in the answer is text for an AI helper.
    """
    return _json.loads(_blueprint_json(path, _options(options)))


def compare(
    a: Union[str, "_os.PathLike[str]"],
    b: Union[str, "_os.PathLike[str]"],
    options: Optional[dict[str, Any]] = None,
) -> dict[str, Any]:
    """Put two files or folders side by side."""
    return _json.loads(_compare_json(a, b, _options(options)))


def tool_status(options: Optional[dict[str, Any]] = None) -> list[dict[str, Any]]:
    """List the outside tools and whether each one is installed.

    The only useful option here is ``config``.
    """
    return _json.loads(_tool_status_json(_options(options)))


def _options(options: Optional[dict[str, Any]]) -> str:
    return _json.dumps(options or {}, default=_os.fspath)
