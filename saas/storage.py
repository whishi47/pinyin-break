from __future__ import annotations

from abc import ABC, abstractmethod
import hashlib
from pathlib import Path
import secrets
import shutil
import time
from typing import Any

from .config import Config


class StorageBackend(ABC):
    backend_name: str

    @abstractmethod
    def put_file(self, sha256: str, local_temp_path: Path, content_type: str) -> str:
        """Persist file and return storage_key."""

    @abstractmethod
    def delete(self, storage_key: str) -> None:
        """Delete physical object safely."""

    def get_local_path(self, storage_key: str) -> Path | None:
        return None

    def get_download_url(self, storage_key: str, ttl: int = 900) -> str | None:
        return None


class LocalStorage(StorageBackend):
    backend_name = "local"

    def __init__(self, blobs_dir: Path):
        self.blobs_dir = blobs_dir.resolve()
        self.blobs_dir.mkdir(parents=True, exist_ok=True)

    def put_file(self, sha256: str, local_temp_path: Path, content_type: str) -> str:
        target = self.blobs_dir / sha256
        if target.is_file():
            local_temp_path.unlink(missing_ok=True)
            return sha256
        try:
            shutil.move(str(local_temp_path), str(target))
        except Exception:
            target.unlink(missing_ok=True)
            raise
        return sha256

    def delete(self, storage_key: str) -> None:
        target = self.blobs_dir / storage_key
        target.unlink(missing_ok=True)

    def get_local_path(self, storage_key: str) -> Path | None:
        target = self.blobs_dir / storage_key
        return target if target.is_file() else None


class OssStorage(StorageBackend):
    backend_name = "oss"

    def __init__(
        self,
        endpoint: str,
        bucket_name: str,
        access_key_id: str,
        access_key_secret: str,
        prefix: str = "blobs/",
        cdn_domain: str = "",
        cdn_auth_key: str = "",
        sign_ttl: int = 900,
        bucket_client: Any = None,
    ):
        self.prefix = prefix.strip().lstrip("/")
        if self.prefix and not self.prefix.endswith("/"):
            self.prefix += "/"
        self.cdn_domain = cdn_domain.strip().rstrip("/")
        self.cdn_auth_key = cdn_auth_key.strip()
        self.sign_ttl = max(60, int(sign_ttl))

        if bucket_client is not None:
            self.bucket = bucket_client
        else:
            if not (endpoint and bucket_name and access_key_id and access_key_secret):
                raise ValueError("启用 OSS 存储时必须配置 OSS_ENDPOINT / OSS_BUCKET / OSS_ACCESS_KEY_ID / OSS_ACCESS_KEY_SECRET。")
            import oss2

            auth = oss2.Auth(access_key_id, access_key_secret)
            self.bucket = oss2.Bucket(auth, endpoint, bucket_name)

    def put_file(self, sha256: str, local_temp_path: Path, content_type: str) -> str:
        key = f"{self.prefix}{sha256}"
        try:
            self.bucket.put_object_from_file(key, str(local_temp_path), headers={"Content-Type": content_type})
        finally:
            local_temp_path.unlink(missing_ok=True)
        return key

    def delete(self, storage_key: str) -> None:
        try:
            self.bucket.delete_object(storage_key)
        except Exception:
            pass

    def get_download_url(self, storage_key: str, ttl: int | None = None) -> str:
        effective_ttl = max(60, int(ttl or self.sign_ttl))
        if self.cdn_domain:
            uri = "/" + storage_key.lstrip("/")
            if self.cdn_auth_key:
                # Aliyun CDN Type A URL authentication
                timestamp = int(time.time()) + effective_ttl
                rand = secrets.token_hex(8)
                uid = "0"
                raw = f"{uri}-{timestamp}-{rand}-{uid}-{self.cdn_auth_key}"
                digest = hashlib.md5(raw.encode("utf-8")).hexdigest()
                return f"{self.cdn_domain}{uri}?auth_key={timestamp}-{rand}-{uid}-{digest}"
            return f"{self.cdn_domain}{uri}"
        return self.bucket.sign_url("GET", storage_key, effective_ttl, slash_safe=True)


class StorageRouter:
    """Supports seamless local -> OSS+CDN migration without breaking existing local blobs."""

    def __init__(self, config: Config, oss_client: Any = None):
        self.local = LocalStorage(config.data_dir / "blobs")
        self.oss: OssStorage | None = None
        if config.storage_backend == "oss" or (
            oss_client is not None
            or (config.oss_endpoint and config.oss_bucket and config.oss_access_key_id and config.oss_access_key_secret)
        ):
            self.oss = OssStorage(
                endpoint=config.oss_endpoint,
                bucket_name=config.oss_bucket,
                access_key_id=config.oss_access_key_id,
                access_key_secret=config.oss_access_key_secret,
                prefix=config.oss_prefix,
                cdn_domain=config.cdn_domain,
                cdn_auth_key=config.cdn_auth_key,
                sign_ttl=config.cdn_sign_ttl,
                bucket_client=oss_client,
            )
        self.active_name = config.storage_backend
        if self.active_name == "oss" and self.oss is None:
            raise ValueError("STORAGE_BACKEND=oss 但未正确配置 OSS 凭据。")

    @property
    def active(self) -> StorageBackend:
        return self.oss if self.active_name == "oss" and self.oss is not None else self.local

    def backend_for(self, name: str) -> StorageBackend:
        if name == "oss":
            if self.oss is None:
                raise RuntimeError("该文件存储在 OSS，但当前未配置 OSS 凭据。")
            return self.oss
        return self.local
