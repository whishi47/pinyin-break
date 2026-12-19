from __future__ import annotations

import base64
import csv
from datetime import datetime, timezone
import json

from flask import Flask, Response, abort, g, jsonify, redirect, request, send_file

from .config import Config
from .db import Database, utcnow
from .release import get_release_manifest
from .services import (
    begin_device_transfer,
    consume_pair_code,
    end_device_transfer,
    is_device_sync_paused,
    mark_device_activity,
    record_daily_usage,
    set_sync_paused_cache,
    store_user_asset,
)
from .storage import StorageRouter
from .validators import HARD_MAX_VIDEO_BYTES, bounded, valid_hash


def create_device_app(config: Config, db: Database, storage: StorageRouter) -> Flask:
    device = Flask("pinyin_break_device")
    device.config["MAX_CONTENT_LENGTH"] = HARD_MAX_VIDEO_BYTES + 1024 * 1024

    @device.before_request
    def authenticate_device():
        if request.endpoint != "device_upload" and (request.content_length or 0) > 32768:
            abort(413)
        if request.endpoint in ("enroll", "health", "release_info", "download_setup_installer"):
            return
        auth_header = request.headers.get("Authorization", "")
        if not auth_header.startswith("Bearer "):
            abort(401)
        token = auth_header[7:].strip()
        if len(token) != 43:
            abort(401)
        with db.connection() as cur:
            row = cur.execute(
                """
                SELECT d.*, u.disabled AS user_disabled
                  FROM devices d
                  JOIN users u ON u.id = d.user_id
                 WHERE d.token = %s
                """,
                (token,),
            ).fetchone()
        if row is None or row.get("user_disabled"):
            abort(401)
        g.device = row
        set_sync_paused_cache(row["id"], bool(row.get("sync_paused")))
        mark_device_activity(row["id"])

    @device.get("/health")
    def health():
        return jsonify(ok=True)

    @device.get("/release")
    def release_info():
        manifest = get_release_manifest(config)
        if not manifest["Sha256"]:
            abort(404)
        return jsonify(manifest)

    @device.get("/download/setup")
    def download_setup_installer():
        if config.installer_url:
            return redirect(config.installer_url, code=302)
        if not config.installer_path.is_file():
            abort(404)
        return send_file(config.installer_path, mimetype="application/octet-stream", conditional=True)

    @device.post("/pair")
    def enroll():
        digits = request.get_data(as_text=True).strip()
        token = consume_pair_code(db, digits)
        if not token:
            abort(403)
        return token, 200, {"Cache-Control": "no-store", "Content-Type": "text/plain"}

    @device.get("/library")
    def library():
        if g.device.get("sync_paused"):
            return jsonify(Assets=[], Paused=True)
        user_id = g.device["user_id"]
        with db.connection() as cur:
            rows = cur.execute(
                """
                SELECT sha256 AS id, name, kind, size_bytes AS size
                  FROM assets
                 WHERE user_id = %s
                 ORDER BY id ASC
                """,
                (user_id,),
            ).fetchall()
        return jsonify(Assets=rows)

    @device.post("/upload/<identity>/<encoded_name>")
    def device_upload(identity: str, encoded_name: str):
        if not valid_hash(identity):
            abort(400)
        try:
            padded = encoded_name + "=" * (-len(encoded_name) % 4)
            name = base64.urlsafe_b64decode(padded).decode("utf-8")
            saved = store_user_asset(
                db=db,
                storage=storage,
                user_id=g.device["user_id"],
                stream=request.stream,
                filename=name,
                temp_dir=config.data_dir / "tmp",
                expected_sha256=identity,
            )
        except (ValueError, UnicodeError, csv.Error) as error:
            return jsonify(Error=str(error)), 400
        return jsonify(Id=saved["sha256"])

    @device.post("/sync")
    def sync():
        payload = request.get_json(silent=True)
        if not isinstance(payload, dict):
            abort(400)
        now_ts = datetime.now(timezone.utc).timestamp()
        status: dict = {"seen": now_ts}
        try:
            for key in ("Today", "Round", "Revision", "Command"):
                status[key] = bounded(payload.get(key), 0, 2147483647, "设备状态格式有误")
        except ValueError:
            abort(400)
        lesson = payload.get("Lesson")
        status["Lesson"] = lesson if lesson in ("Typing", "Video", "Choice") else "None"
        game = payload.get("Game")
        if isinstance(game, str) and game.lower().endswith(".exe") and len(game) <= 260:
            status["Game"] = game.replace("\\", "/").split("/")[-1]
        timing = payload.get("Timing")
        if timing in ("playing", "idle", "disabled"):
            status["Timing"] = timing

        active_app = payload.get("ActiveApp")
        if isinstance(active_app, str) and len(active_app) <= 120:
            status["ActiveApp"] = active_app.strip()
        active_title = payload.get("ActiveTitle")
        if isinstance(active_title, str) and len(active_title) <= 120:
            status["ActiveTitle"] = active_title.strip()
        active_path = payload.get("ActivePath")
        if isinstance(active_path, str) and len(active_path) <= 260:
            status["ActivePath"] = active_path.strip()

        watched_raw = payload.get("WatchedGames")
        if isinstance(watched_raw, list):
            watched_clean = []
            for item in watched_raw[:21]:
                if isinstance(item, str) and 0 < len(item.strip()) <= 260 and item.strip().lower().endswith(".exe"):
                    watched_clean.append(item.strip())
            status["WatchedGames"] = watched_clean

        apps_raw = payload.get("OpenApps")
        if isinstance(apps_raw, list):
            apps_clean = []
            for item in apps_raw[:15]:
                if not isinstance(item, dict):
                    continue
                name = str(item.get("Name") or "").strip()[:120]
                title = str(item.get("Title") or "").strip()[:120]
                path = str(item.get("Path") or "").strip()[:260]
                if name and path and path.lower().endswith(".exe"):
                    apps_clean.append({"Name": name, "Title": title, "Path": path})
            status["OpenApps"] = apps_clean

        client_date = payload.get("Date") if isinstance(payload.get("Date"), str) else None
        raw_reset = payload.get("TimerReset", 0)
        try:
            timer_reset = bounded(raw_reset, 0, 2147483647, "设备状态格式有误")
        except ValueError:
            timer_reset = 0
        status["TimerReset"] = timer_reset
        device_id = g.device["id"]
        with db.transaction() as cur:
            prev_row = cur.execute("SELECT status_json FROM devices WHERE id = %s", (device_id,)).fetchone()
            prev_status = json.loads(prev_row["status_json"]) if (prev_row and prev_row.get("status_json")) else {}
            prev_timer_reset = int(prev_status.get("TimerReset", 0) or 0)
            force_reset = timer_reset > prev_timer_reset
            cur.execute(
                "UPDATE devices SET status_json = %s, last_seen_at = %s WHERE id = %s",
                (json.dumps(status, ensure_ascii=False), utcnow(), device_id),
            )
            record_daily_usage(
                cur,
                device_id,
                int(status["Today"]),
                str(status["Lesson"]),
                client_date=client_date,
                force_reset=force_reset,
            )
            fresh = cur.execute(
                "SELECT policy_json, command_json FROM devices WHERE id = %s",
                (device_id,),
            ).fetchone()
        policy = json.loads(fresh["policy_json"]) if (fresh and fresh.get("policy_json")) else None
        command = json.loads(fresh["command_json"]) if (fresh and fresh.get("command_json")) else None
        if command and (int(command["Id"]) <= status["Command"] or float(command["Expires"]) <= now_ts):
            command = None
        return jsonify(Policy=policy, Command=command)

    @device.get("/files/<identity>")
    def download(identity: str):
        if not valid_hash(identity):
            abort(404)
        user_id = g.device["user_id"]
        with db.connection() as cur:
            row = cur.execute(
                """
                SELECT a.kind, b.storage_backend, b.storage_key
                  FROM assets a
                  JOIN storage_blobs b ON b.sha256 = a.sha256
                 WHERE a.user_id = %s AND a.sha256 = %s
                """,
                (user_id, identity),
            ).fetchone()
        if row is None:
            abort(404)

        if g.device.get("sync_paused") or is_device_sync_paused(g.device["id"]):
            abort(503)

        mime = "video/mp4" if row["kind"] == "video" else "text/csv; charset=utf-8"
        backend = storage.backend_for(row["storage_backend"])
        if row["storage_backend"] == "oss":
            signed_url = backend.get_download_url(row["storage_key"])
            if not signed_url:
                abort(404)
            return redirect(signed_url, code=302)

        local_path = backend.get_local_path(row["storage_key"])
        if local_path is None or not local_path.is_file():
            abort(404)
        device_id = g.device["id"]
        file_size = local_path.stat().st_size
        begin_device_transfer(device_id)

        def generate_abortable():
            try:
                with local_path.open("rb") as fh:
                    while True:
                        if is_device_sync_paused(device_id):
                            # Parent requested immediate sync pause: terminate transfer cleanly
                            break
                        chunk = fh.read(65536)
                        if not chunk:
                            break
                        yield chunk
            finally:
                end_device_transfer(device_id)

        return Response(
            generate_abortable(),
            mimetype=mime,
            headers={"Content-Length": str(file_size), "Cache-Control": "no-store"},
        )

    return device
