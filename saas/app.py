from __future__ import annotations

import argparse
from pathlib import Path
import threading

from cheroot.ssl.builtin import BuiltinSSLAdapter
from cheroot.wsgi import Server

from .auth import ensure_admin_account
from .config import Config, ensure_tls_credentials
from .db import Database
from .device_app import create_device_app
from .storage import StorageRouter
from .validators import HARD_MAX_VIDEO_BYTES
from .web_app import create_web_app


def build_apps(config: Config, oss_client=None):
    db = Database(config)
    db.init_schema()
    if config.admin_username and config.admin_password:
        created = ensure_admin_account(db, config.admin_username, config.admin_password)
        if created:
            print(f"[SaaS] Initialized admin account: {config.admin_username}", flush=True)
    else:
        print("[SaaS] Warning: ADMIN_USERNAME / ADMIN_PASSWORD not set; no default admin initialized.", flush=True)

    storage = StorageRouter(config, oss_client=oss_client)
    cert_path, key_path, fingerprint = ensure_tls_credentials(config.cert_path, config.key_path)
    web_app = create_web_app(config, db, storage, cert_fingerprint=fingerprint)
    device_app = create_device_app(config, db, storage)
    return db, storage, web_app, device_app, cert_path, key_path, fingerprint


def main():
    parser = argparse.ArgumentParser(description="学习休息站 SaaS 家长控制台 & 设备同步服务")
    parser.add_argument("--env-file", type=Path, default=None, help="指定 .env 配置文件路径")
    args = parser.parse_args()

    config = Config.from_env(args.env_file)
    _, _, web_app, device_app, cert_path, key_path, fingerprint = build_apps(config)

    web_server = Server((config.web_host, config.web_port), web_app, numthreads=8)
    device_server = Server((config.device_host, config.device_port), device_app, numthreads=8)
    device_server.ssl_adapter = BuiltinSSLAdapter(str(cert_path), str(key_path))
    web_server.max_request_body_size = 2 * 1024 * 1024 * 1024 + 4 * 1024 * 1024
    device_server.max_request_body_size = HARD_MAX_VIDEO_BYTES + 2 * 1024 * 1024

    device_server.prepare()
    try:
        web_server.prepare()
        peer_thread = threading.Thread(target=device_server.serve, daemon=True)
        peer_thread.start()
        print(f"[SaaS] Parent & Admin Web Console: http://{config.web_host}:{config.web_port}", flush=True)
        print(f"[SaaS] Device HTTPS Endpoint:      https://{config.public_device_host}:{config.device_port}", flush=True)
        print(f"[SaaS] TLS Cert SHA-256:           {fingerprint}", flush=True)
        print(f"[SaaS] Active Storage Backend:     {config.storage_backend}", flush=True)
        try:
            web_server.serve()
        finally:
            web_server.stop()
    except KeyboardInterrupt:
        pass
    finally:
        device_server.stop()


if __name__ == "__main__":
    main()
