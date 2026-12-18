from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import threading
from typing import Any

from .config import Config


_CACHE_LOCK = threading.Lock()
_HASH_CACHE: dict[str, tuple[int, int, str]] = {}


def _file_sha256(path: Path) -> tuple[int, str]:
    stat = path.stat()
    key = str(path.resolve())
    with _CACHE_LOCK:
        cached = _HASH_CACHE.get(key)
        if cached and cached[0] == stat.st_mtime_ns and cached[1] == stat.st_size:
            return stat.st_size, cached[2]
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        while chunk := fh.read(1024 * 1024):
            digest.update(chunk)
    hex_hash = digest.hexdigest()
    with _CACHE_LOCK:
        _HASH_CACHE[key] = (stat.st_mtime_ns, stat.st_size, hex_hash)
    return stat.st_size, hex_hash


def get_release_manifest(config: Config) -> dict[str, Any]:
    meta_path = config.installer_path.parent / "release.json"
    file_meta: dict[str, Any] = {}
    if meta_path.is_file():
        try:
            file_meta = json.loads(meta_path.read_text(encoding="utf-8"))
        except Exception:
            file_meta = {}

    version = (os.environ.get("APP_VERSION") or file_meta.get("version") or "2.4.0").strip()
    notes = (
        os.environ.get("APP_RELEASE_NOTES")
        or file_meta.get("notes")
        or "包含最新安全优化与云端同步增强。"
    ).strip()

    size = 0
    sha256 = (os.environ.get("INSTALLER_SHA256") or file_meta.get("sha256") or "").strip().lower()
    if config.installer_path.is_file():
        size, computed = _file_sha256(config.installer_path)
        if not config.installer_url or not sha256:
            sha256 = computed

    return {
        "Version": version,
        "Sha256": sha256,
        "Size": size,
        "Notes": notes,
        "DownloadPath": "/download/setup",
    }
