from __future__ import annotations

import csv
from datetime import datetime, timedelta, timezone
import hashlib
import json
from pathlib import Path
import secrets
import threading
from typing import Any
import zipfile

from .db import Database, parse_dt, utcnow
from .plans import Entitlement, effective_entitlement, format_bytes
from .storage import StorageRouter
from .validators import MODES, SUBJECTS, bounded, save_stream_to_temp


_ACTIVITY_LOCK = threading.Lock()
_ACTIVE_TRANSFERS: dict[int, int] = {}
_LAST_ACTIVITY_TS: dict[int, float] = {}
_SYNC_PAUSED_MAP: dict[int, bool] = {}

MAX_ZIP_UPLOAD_BYTES = 2 * 1024 * 1024 * 1024  # 2 GB cap per ZIP bundle
MAX_ZIP_FILES = 200

DEFAULT_STORE_SETTINGS: dict[str, Any] = {
    "announcement": "",
    "buy_url": "",
    "contact_text": "请联系客服微信或购买店铺获取激活/扩容卡密，付款后秒发卡密。",
    "buy_guide": "1. 选择需要的套餐或扩容卡联系客服/店铺下单；\n2. 拿到 PB-XXXX-XXXX-XXXX 格式卡密；\n3. 回到本页下方输入卡密即可实时生效（高阶套餐与扩容卡均自动包含基础买断权限）。",
    "price_basic": "¥29.9 / 永久买断",
    "price_pro": "¥49 / 年",
    "price_plus": "¥99 / 年",
    "price_addon_2g": "¥19 / 年",
    "price_addon_5g": "¥39 / 年",
}


def set_sync_paused_cache(device_id: int, paused: bool) -> None:
    with _ACTIVITY_LOCK:
        _SYNC_PAUSED_MAP[device_id] = bool(paused)


def is_device_sync_paused(device_id: int) -> bool:
    with _ACTIVITY_LOCK:
        return _SYNC_PAUSED_MAP.get(device_id, False)


def log_audit(
    db: Database,
    user_id: int,
    action: str,
    summary: str,
    device_id: int | None = None,
    detail: dict[str, Any] | None = None,
) -> None:
    try:
        with db.transaction() as cur:
            cur.execute(
                """
                INSERT INTO audit_logs (user_id, device_id, action, summary, detail_json, created_at)
                VALUES (%s, %s, %s, %s, %s, %s)
                """,
                (
                    user_id,
                    device_id,
                    action[:48],
                    summary[:255],
                    json.dumps(detail, ensure_ascii=False) if detail else None,
                    utcnow(),
                ),
            )
    except Exception:
        pass


def record_daily_usage(
    cur,
    device_id: int,
    today_seconds: int,
    lesson: str,
    client_date: str | None = None,
    now_china: datetime | None = None,
    force_reset: bool = False,
) -> None:
    china = timezone(timedelta(hours=8))
    china_now = now_china or datetime.now(china)
    server_date = china_now.strftime("%Y-%m-%d")
    stat_date = server_date
    if client_date and len(client_date) == 10:
        try:
            parsed_client = datetime.strptime(client_date, "%Y-%m-%d").date()
            if abs((parsed_client - china_now.date()).days) <= 1:
                stat_date = client_date
        except ValueError:
            pass
    now = utcnow()
    safe_today = max(0, today_seconds)
    existing = cur.execute(
        "SELECT game_seconds, lesson_count, last_lesson FROM daily_usage WHERE device_id = %s AND stat_date = %s",
        (device_id, stat_date),
    ).fetchone()
    if existing is None:
        initial_lessons = 1 if lesson in ("Typing", "Video", "Choice") else 0
        cur.execute(
            """
            INSERT INTO daily_usage (device_id, stat_date, game_seconds, lesson_count, last_lesson, updated_at)
            VALUES (%s, %s, %s, %s, %s, %s)
            """,
            (device_id, stat_date, safe_today, initial_lessons, lesson, now),
        )
    else:
        prev_seconds = int(existing["game_seconds"] or 0)
        prev_lessons = int(existing["lesson_count"] or 0)
        prev_last = existing["last_lesson"] or "None"
        # 若家长主动重置计时，或孩子端在午夜刚过 10 分钟内完成跨天归零，以孩子端最新真实值为准，避免被旧值锁死
        midnight_window = china_now.hour == 0 and china_now.minute < 10
        if force_reset or (midnight_window and safe_today < prev_seconds):
            next_seconds = safe_today
        else:
            next_seconds = max(prev_seconds, safe_today)
        triggered = prev_last == "None" and lesson in ("Typing", "Video", "Choice")
        next_lessons = prev_lessons + (1 if triggered else 0)
        cur.execute(
            """
            UPDATE daily_usage
               SET game_seconds = %s, lesson_count = %s, last_lesson = %s, updated_at = %s
             WHERE device_id = %s AND stat_date = %s
            """,
            (next_seconds, next_lessons, lesson, now, device_id, stat_date),
        )


def get_device_usage_history(db: Database, device_id: int | None, days: int = 7) -> list[dict[str, Any]]:
    days = min(30, max(1, days))
    china = timezone(timedelta(hours=8))
    today = datetime.now(china).date()
    dates = [(today - timedelta(days=i)).strftime("%Y-%m-%d") for i in range(days - 1, -1, -1)]
    by_date: dict[str, dict[str, Any]] = {}
    if device_id:
        with db.connection() as cur:
            rows = cur.execute(
                """
                SELECT stat_date, game_seconds, lesson_count
                  FROM daily_usage
                 WHERE device_id = %s AND stat_date >= %s
                 ORDER BY stat_date ASC
                """,
                (device_id, dates[0]),
            ).fetchall()
        by_date = {r["stat_date"]: r for r in rows}
    result = []
    for d in dates:
        row = by_date.get(d)
        sec = int(row["game_seconds"] or 0) if row else 0
        lessons = int(row["lesson_count"] or 0) if row else 0
        result.append(
            {
                "date": d,
                "label": d[5:],
                "game_seconds": sec,
                "game_minutes": round(sec / 60, 1),
                "lesson_count": lessons,
            }
        )
    return result


def get_store_settings(db: Database) -> dict[str, Any]:
    merged = dict(DEFAULT_STORE_SETTINGS)
    with db.connection() as cur:
        row = cur.execute("SELECT setting_value FROM app_settings WHERE setting_key = %s", ("store",)).fetchone()
    if row and row.get("setting_value"):
        try:
            saved = json.loads(row["setting_value"])
            if isinstance(saved, dict):
                for k in DEFAULT_STORE_SETTINGS:
                    if k in saved and saved[k] is not None:
                        merged[k] = str(saved[k])
        except Exception:
            pass
    return merged


def save_store_settings(db: Database, payload: dict[str, Any]) -> dict[str, Any]:
    current = get_store_settings(db)
    for k in DEFAULT_STORE_SETTINGS:
        if k in payload and payload[k] is not None:
            current[k] = str(payload[k]).strip()[:1000]
    now = utcnow()
    encoded = json.dumps(current, ensure_ascii=False)
    with db.transaction() as cur:
        existing = cur.execute("SELECT setting_key FROM app_settings WHERE setting_key = %s", ("store",)).fetchone()
        if existing:
            cur.execute(
                "UPDATE app_settings SET setting_value = %s, updated_at = %s WHERE setting_key = %s",
                (encoded, now, "store"),
            )
        else:
            cur.execute(
                "INSERT INTO app_settings (setting_key, setting_value, updated_at) VALUES (%s, %s, %s)",
                ("store", encoded, now),
            )
    return current


def _decode_zip_name(info: zipfile.ZipInfo) -> str:
    raw = info.filename
    if not (info.flag_bits & 0x800):
        try:
            raw_bytes = raw.encode("cp437")
            try:
                raw = raw_bytes.decode("utf-8")
            except UnicodeDecodeError:
                raw = raw_bytes.decode("gb18030", errors="replace")
        except Exception:
            pass
    return raw.replace("\\", "/").lstrip("/")


def store_user_zip_bundle(
    db: Database,
    storage: StorageRouter,
    user_id: int,
    stream,
    zip_filename: str,
    temp_dir: Path,
) -> dict[str, Any]:
    with db.connection() as cur:
        user = cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()
    if user is None or user.get("disabled"):
        raise ValueError("账号不可用。")
    ent = effective_entitlement(user)
    if not ent.active:
        raise ValueError("账号尚未激活，请先兑换卡密后再上传压缩包。")

    temp_dir.mkdir(parents=True, exist_ok=True)
    zip_tmp = temp_dir / f"bundle-{secrets.token_hex(12)}.zip"
    zip_size = 0
    try:
        with zip_tmp.open("xb") as dest:
            while chunk := stream.read(1024 * 1024):
                zip_size += len(chunk)
                if zip_size > MAX_ZIP_UPLOAD_BYTES:
                    raise ValueError("单个 ZIP 压缩包不能超过 2 GB。")
                dest.write(chunk)
        if zip_size == 0:
            raise ValueError("压缩包是空的。")
        if not zipfile.is_zipfile(zip_tmp):
            raise ValueError("仅支持标准 ZIP 格式压缩包（.zip）。")

        succeeded: list[dict[str, Any]] = []
        failed: list[dict[str, str]] = []
        skipped_count = 0
        processed = 0

        with zipfile.ZipFile(zip_tmp, "r") as zf:
            for info in zf.infolist():
                if info.is_dir():
                    continue
                rel_name = _decode_zip_name(info)
                parts = [p for p in rel_name.split("/") if p]
                if not parts or any(p in (".", "..") for p in parts):
                    skipped_count += 1
                    continue
                if parts[0] == "__MACOSX" or any(p.startswith(".") for p in parts):
                    skipped_count += 1
                    continue
                clean_rel = "/".join(parts)
                ext = Path(clean_rel).suffix.lower()
                if ext not in (".mp4", ".csv"):
                    skipped_count += 1
                    continue
                processed += 1
                if processed > MAX_ZIP_FILES:
                    failed.append({"name": clean_rel, "error": f"单个压缩包最多导入 {MAX_ZIP_FILES} 个素材文件。"})
                    break
                if ext == ".mp4" and info.file_size > ent.single_file_limit_bytes:
                    failed.append(
                        {
                            "name": clean_rel,
                            "error": f"文件大小 {format_bytes(info.file_size)} 超过套餐单文件上限（{format_bytes(ent.single_file_limit_bytes)}）。",
                        }
                    )
                    continue
                try:
                    with zf.open(info, "r") as entry_stream:
                        saved = store_user_asset(
                            db=db,
                            storage=storage,
                            user_id=user_id,
                            stream=entry_stream,
                            filename=clean_rel,
                            temp_dir=temp_dir,
                        )
                    succeeded.append(
                        {
                            "id": saved["id"],
                            "name": saved["name"],
                            "kind": saved["kind"],
                            "size_bytes": saved["size_bytes"],
                            "size_text": format_bytes(saved["size_bytes"]),
                        }
                    )
                except Exception as err:
                    failed.append({"name": clean_rel, "error": str(err)})

        if not succeeded and not failed:
            raise ValueError("压缩包中没有找到可导入的 MP4 视频或 CSV 题库。")

        return {
            "zip_name": Path(zip_filename or "bundle.zip").name,
            "succeeded": succeeded,
            "failed": failed,
            "skipped_count": skipped_count,
        }
    finally:
        zip_tmp.unlink(missing_ok=True)


def set_device_sync_paused(db: Database, user_id: int, device_id: int, paused: bool) -> bool:
    with db.transaction() as cur:
        dev = cur.execute(
            "SELECT id, name FROM devices WHERE id = %s AND user_id = %s FOR UPDATE",
            (device_id, user_id),
        ).fetchone()
        if dev is None:
            raise ValueError("设备不存在。")
        cur.execute("UPDATE devices SET sync_paused = %s WHERE id = %s", (1 if paused else 0, device_id))
    set_sync_paused_cache(device_id, paused)
    log_audit(
        db,
        user_id,
        "sync_pause" if paused else "sync_resume",
        f"{'暂停并中断' if paused else '恢复'}「{dev['name']}」的视频素材同步",
        device_id=device_id,
    )
    return paused


def mark_device_activity(device_id: int) -> None:
    now_ts = datetime.now(timezone.utc).timestamp()
    with _ACTIVITY_LOCK:
        _LAST_ACTIVITY_TS[device_id] = now_ts


def begin_device_transfer(device_id: int) -> None:
    now_ts = datetime.now(timezone.utc).timestamp()
    with _ACTIVITY_LOCK:
        _ACTIVE_TRANSFERS[device_id] = _ACTIVE_TRANSFERS.get(device_id, 0) + 1
        _LAST_ACTIVITY_TS[device_id] = now_ts


def end_device_transfer(device_id: int) -> None:
    now_ts = datetime.now(timezone.utc).timestamp()
    with _ACTIVITY_LOCK:
        left = max(0, _ACTIVE_TRANSFERS.get(device_id, 0) - 1)
        if left == 0:
            _ACTIVE_TRANSFERS.pop(device_id, None)
        else:
            _ACTIVE_TRANSFERS[device_id] = left
        _LAST_ACTIVITY_TS[device_id] = now_ts


def get_device_live_state(device_id: int | None) -> tuple[bool, float]:
    if not device_id:
        return False, 0.0
    with _ACTIVITY_LOCK:
        transferring = _ACTIVE_TRANSFERS.get(device_id, 0) > 0
        last_ts = _LAST_ACTIVITY_TS.get(device_id, 0.0)
    return transferring, last_ts


def get_user_used_bytes(cur, user_id: int) -> int:
    row = cur.execute(
        "SELECT COALESCE(SUM(size_bytes), 0) AS total FROM assets WHERE user_id = %s",
        (user_id,),
    ).fetchone()
    return int(row["total"] or 0) if row else 0


def store_user_asset(
    db: Database,
    storage: StorageRouter,
    user_id: int,
    stream,
    filename: str,
    temp_dir: Path,
    expected_sha256: str | None = None,
) -> dict[str, Any]:
    with db.connection() as cur:
        user = cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()
    if user is None or user.get("disabled"):
        raise ValueError("账号不可用。")
    entitlement = effective_entitlement(user)
    if not entitlement.active:
        raise ValueError("账号尚未激活，请先在控制台输入卡密激活。")

    tmp_path, clean_name, kind, sha256, size = save_stream_to_temp(
        stream=stream,
        filename=filename,
        single_file_limit_bytes=entitlement.single_file_limit_bytes,
        temp_dir=temp_dir,
        expected_sha256=expected_sha256,
    )
    content_type = "video/mp4" if kind == "video" else "text/csv; charset=utf-8"
    uploaded_new_blob: tuple[str, str] | None = None
    try:
        with db.transaction() as cur:
            locked_user = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (user_id,)).fetchone()
            if locked_user is None or locked_user.get("disabled"):
                raise ValueError("账号不可用。")
            ent = effective_entitlement(locked_user)
            if not ent.active:
                raise ValueError("账号尚未激活，请先兑换卡密。")
            if kind == "video" and size > ent.single_file_limit_bytes:
                raise ValueError(
                    f"单文件超过当前套餐上限（{format_bytes(ent.single_file_limit_bytes)}），请升级套餐。"
                )

            existing_asset = cur.execute(
                "SELECT * FROM assets WHERE user_id = %s AND sha256 = %s",
                (user_id, sha256),
            ).fetchone()
            if existing_asset is not None:
                if existing_asset["name"] != clean_name:
                    cur.execute(
                        "UPDATE assets SET name = %s WHERE id = %s",
                        (clean_name, existing_asset["id"]),
                    )
                    existing_asset["name"] = clean_name
                tmp_path.unlink(missing_ok=True)
                return existing_asset

            used = get_user_used_bytes(cur, user_id)
            if used + size > ent.quota_bytes:
                remaining = max(0, ent.quota_bytes - used)
                raise ValueError(
                    f"云存储空间不足：剩余 {format_bytes(remaining)}，本次上传需要 {format_bytes(size)}。"
                    "请删除旧素材或兑换存储扩容/升级卡密。"
                )

            blob = cur.execute("SELECT * FROM storage_blobs WHERE sha256 = %s FOR UPDATE", (sha256,)).fetchone()
            now = utcnow()
            if blob is not None:
                cur.execute(
                    "UPDATE storage_blobs SET ref_count = ref_count + 1 WHERE sha256 = %s",
                    (sha256,),
                )
                tmp_path.unlink(missing_ok=True)
            else:
                backend = storage.active
                storage_key = backend.put_file(sha256, tmp_path, content_type)
                uploaded_new_blob = (backend.backend_name, storage_key)
                cur.execute(
                    """
                    INSERT INTO storage_blobs (sha256, storage_backend, storage_key, size_bytes, ref_count, created_at)
                    VALUES (%s, %s, %s, %s, 1, %s)
                    """,
                    (sha256, backend.backend_name, storage_key, size, now),
                )

            cur.execute(
                """
                INSERT INTO assets (user_id, sha256, name, kind, size_bytes, created_at)
                VALUES (%s, %s, %s, %s, %s, %s)
                """,
                (user_id, sha256, clean_name, kind, size, now),
            )
            asset_id = cur.lastrowid
            return cur.execute("SELECT * FROM assets WHERE id = %s", (asset_id,)).fetchone()
    except Exception:
        tmp_path.unlink(missing_ok=True)
        if uploaded_new_blob is not None:
            backend_name, storage_key = uploaded_new_blob
            try:
                storage.backend_for(backend_name).delete(storage_key)
            except Exception:
                pass
        raise


def delete_user_asset(db: Database, storage: StorageRouter, user_id: int, asset_id: int) -> str:
    blob_to_delete: tuple[str, str] | None = None
    with db.transaction() as cur:
        cur.execute("SELECT id FROM users WHERE id = %s FOR UPDATE", (user_id,))
        asset = cur.execute(
            "SELECT * FROM assets WHERE id = %s AND user_id = %s FOR UPDATE",
            (asset_id, user_id),
        ).fetchone()
        if asset is None:
            raise ValueError("素材不存在或无权删除。")

        sha256 = asset["sha256"]
        asset_name = asset["name"]
        cur.execute("DELETE FROM assets WHERE id = %s AND user_id = %s", (asset_id, user_id))

        # Remove deleted asset references from this user's devices cleanly
        devices = cur.execute("SELECT id, policy_json FROM devices WHERE user_id = %s FOR UPDATE", (user_id,)).fetchall()
        for dev in devices:
            if not dev["policy_json"]:
                continue
            policy = json.loads(dev["policy_json"])
            changed = False
            if policy.get("Bank") == sha256:
                policy["Bank"] = ""
                changed = True
            videos = policy.get("Videos") or []
            if sha256 in videos:
                names = policy.get("VideoNames") or []
                new_videos = []
                new_names = []
                for idx, vid in enumerate(videos):
                    if vid != sha256:
                        new_videos.append(vid)
                        if idx < len(names):
                            new_names.append(names[idx])
                policy["Videos"] = new_videos
                policy["VideoNames"] = new_names
                changed = True
            if changed:
                cur.execute(
                    "UPDATE devices SET policy_json = %s WHERE id = %s",
                    (json.dumps(policy, ensure_ascii=False), dev["id"]),
                )

        blob = cur.execute("SELECT * FROM storage_blobs WHERE sha256 = %s FOR UPDATE", (sha256,)).fetchone()
        if blob is not None:
            next_ref = int(blob["ref_count"]) - 1
            if next_ref <= 0:
                cur.execute("DELETE FROM storage_blobs WHERE sha256 = %s", (sha256,))
                blob_to_delete = (blob["storage_backend"], blob["storage_key"])
            else:
                cur.execute("UPDATE storage_blobs SET ref_count = %s WHERE sha256 = %s", (next_ref, sha256))

    if blob_to_delete is not None:
        backend_name, storage_key = blob_to_delete
        try:
            storage.backend_for(backend_name).delete(storage_key)
        except Exception:
            pass
    return asset_name


def create_pair_code(
    db: Database,
    user_id: int,
    device_id: int | None = None,
    device_name: str = "孩子的电脑",
) -> dict[str, Any]:
    clean_name = (device_name or "孩子的电脑").strip()[:64] or "孩子的电脑"
    now = utcnow()
    expires = now + timedelta(seconds=600)
    with db.transaction() as cur:
        user = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (user_id,)).fetchone()
        if user is None or user.get("disabled"):
            raise ValueError("账号不可用。")
        ent = effective_entitlement(user, now)
        if not ent.active:
            raise ValueError("账号尚未激活，请先兑换卡密后再配对孩子电脑。")

        if device_id is not None:
            dev = cur.execute(
                "SELECT id, name FROM devices WHERE id = %s AND user_id = %s",
                (device_id, user_id),
            ).fetchone()
            if dev is None:
                raise ValueError("目标设备不存在。")
            clean_name = dev["name"]
        else:
            count_row = cur.execute(
                "SELECT COUNT(*) AS cnt FROM devices WHERE user_id = %s",
                (user_id,),
            ).fetchone()
            current_devices = int(count_row["cnt"] or 0)
            if current_devices >= ent.max_devices:
                raise ValueError(
                    f"当前套餐最多绑定 {ent.max_devices} 台孩子电脑（已绑定 {current_devices} 台）。"
                    "可对已有设备点「重新配对」，或解绑旧设备 / 升级更高套餐。"
                )

        # Clean expired codes and replace previous pending code for this user
        cur.execute("DELETE FROM pair_codes WHERE expires_at <= %s OR user_id = %s", (now, user_id))
        for _ in range(20):
            digits = f"{secrets.randbelow(100000000):08d}"
            exists = cur.execute("SELECT code FROM pair_codes WHERE code = %s", (digits,)).fetchone()
            if exists is None:
                cur.execute(
                    """
                    INSERT INTO pair_codes (code, user_id, device_id, device_name, expires_at, attempts_left, created_at)
                    VALUES (%s, %s, %s, %s, %s, 5, %s)
                    """,
                    (digits, user_id, device_id, clean_name, expires, now),
                )
                return {"code": digits, "seconds": 600}
        raise RuntimeError("生成配对码失败，请重试。")


def consume_pair_code(db: Database, digits: str) -> str | None:
    if len(digits) != 8 or not digits.isdigit():
        return None
    now = utcnow()
    with db.transaction() as cur:
        invitation = cur.execute(
            "SELECT * FROM pair_codes WHERE code = %s FOR UPDATE",
            (digits,),
        ).fetchone()
        if invitation is None:
            return None
        if parse_dt(invitation["expires_at"]) <= now:
            cur.execute("DELETE FROM pair_codes WHERE code = %s", (digits,))
            return None

        user = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (invitation["user_id"],)).fetchone()
        if user is None or user.get("disabled"):
            cur.execute("DELETE FROM pair_codes WHERE code = %s", (digits,))
            return None
        ent = effective_entitlement(user, now)
        if not ent.active:
            cur.execute("DELETE FROM pair_codes WHERE code = %s", (digits,))
            return None

        token = secrets.token_urlsafe(32)  # 43 URL-safe chars
        device_id = invitation["device_id"]
        if device_id is not None:
            cur.execute(
                "UPDATE devices SET token = %s, last_seen_at = %s WHERE id = %s AND user_id = %s",
                (token, now, device_id, user["id"]),
            )
            if cur.rowcount == 0:
                device_id = None

        if device_id is None:
            count_row = cur.execute(
                "SELECT COUNT(*) AS cnt FROM devices WHERE user_id = %s",
                (user["id"],),
            ).fetchone()
            if int(count_row["cnt"] or 0) >= ent.max_devices:
                cur.execute("DELETE FROM pair_codes WHERE code = %s", (digits,))
                return None
            cur.execute(
                """
                INSERT INTO devices (user_id, name, token, policy_revision, command_seq, created_at)
                VALUES (%s, %s, %s, 0, 0, %s)
                """,
                (user["id"], invitation["device_name"], token, now),
            )

        cur.execute("DELETE FROM pair_codes WHERE code = %s", (digits,))
        return token


def _bank_is_generic(storage: StorageRouter, blob: dict[str, Any]) -> bool | None:
    if blob["storage_backend"] != "local":
        return None
    local_path = storage.local.get_local_path(blob["storage_key"])
    if local_path is None:
        return None
    with local_path.open(encoding="utf-8-sig", newline="") as handle:
        columns = next(csv.reader(handle), [])
    return [c.strip() for c in columns] == ["题目", "答案"]


def publish_device_policy(
    db: Database,
    storage: StorageRouter,
    user_id: int,
    device_id: int,
    form,
) -> dict[str, Any]:
    minutes = bounded(form.get("minutes"), 1, 240, "游戏时间需为 1–240 分钟。")
    practice = bounded(form.get("practice"), 6, 96, "练习字数需为 6–96。")
    mode = form.get("mode")
    if mode not in MODES:
        raise ValueError("请选择学习任务。")
    subject = form.get("subject", "Pinyin")
    if subject not in SUBJECTS:
        raise ValueError("请选择有效学习科目。")
    bank = (form.get("bank") or "").strip()
    videos = list(dict.fromkeys(form.getlist("video")))
    tasks = list(dict.fromkeys(form.getlist("tasks")))
    if any(t not in (*SUBJECTS, "Video") for t in tasks) or len(tasks) > len(SUBJECTS) + 1:
        raise ValueError("交替任务无效。")
    if mode == "Alternating" and not tasks and not form.get("tasks_configured"):
        tasks = [subject, "Video"]
    if mode == "Alternating" and len(tasks) < 2:
        raise ValueError("交替练习至少勾选两项。")
    needs_video = mode == "Video" or (mode == "Alternating" and "Video" in tasks)
    if len(videos) > 200 or (needs_video and not videos):
        raise ValueError("请为视频模式选择 1–200 段已上传的视频。")

    with db.transaction() as cur:
        dev = cur.execute(
            "SELECT * FROM devices WHERE id = %s AND user_id = %s FOR UPDATE",
            (device_id, user_id),
        ).fetchone()
        if dev is None:
            raise ValueError("请先配对一台孩子电脑，再发布学习计划。")

        asset_rows = cur.execute(
            """
            SELECT a.sha256, a.kind, a.name, b.storage_backend, b.storage_key
              FROM assets a
              JOIN storage_blobs b ON b.sha256 = a.sha256
             WHERE a.user_id = %s
            """,
            (user_id,),
        ).fetchall()
        by_sha = {row["sha256"]: row for row in asset_rows}

        if (bank and (bank not in by_sha or by_sha[bank]["kind"] != "bank")) or any(
            v not in by_sha or by_sha[v]["kind"] != "video" for v in videos
        ):
            raise ValueError("选中的素材已不可用，请刷新页面后重试。")

        if bank:
            if subject == "WorkBuddy":
                raise ValueError("AI 启蒙使用内置阅读选择题课程，请将学习题库设为内置题库。")
            is_generic = _bank_is_generic(storage, by_sha[bank])
            if is_generic is not None and (is_generic == (subject == "Pinyin")):
                raise ValueError("题库与科目不匹配：拼音用「汉字,拼音」，其他科目用「题目,答案」。")

        next_rev = int(dev["policy_revision"] or 0) + 1
        policy = {
            "Revision": next_rev,
            "Minutes": minutes,
            "PracticeLength": practice,
            "Mode": mode,
            "Subject": subject,
            "Tasks": tasks,
            "Bank": bank,
            "Videos": videos,
            "VideoNames": [by_sha[v]["name"] for v in videos],
        }
        cur.execute(
            "UPDATE devices SET policy_json = %s, policy_revision = %s WHERE id = %s",
            (json.dumps(policy, ensure_ascii=False), next_rev, device_id),
        )
        return policy


def send_device_command(
    db: Database,
    user_id: int,
    device_id: int,
    action: str,
    target: str = "",
) -> dict[str, Any]:
    if action not in ("start", "release", "reset_round", "reset_today", "add_game", "remove_game"):
        raise ValueError("无效的操作指令。")
    clean_target = (target or "").strip()
    if action in ("add_game", "remove_game"):
        lower_target = clean_target.lower()
        if (
            not clean_target
            or len(clean_target) > 260
            or not lower_target.endswith(".exe")
            or any(ord(ch) < 32 for ch in clean_target)
            or lower_target.endswith("\\pinyinbreak.exe")
            or lower_target == "pinyinbreak.exe"
        ):
            raise ValueError("无效的目标游戏程序路径。")
    with db.transaction() as cur:
        dev = cur.execute(
            "SELECT * FROM devices WHERE id = %s AND user_id = %s FOR UPDATE",
            (device_id, user_id),
        ).fetchone()
        if dev is None:
            raise ValueError("请先配对孩子电脑再发送远程指令。")
        next_seq = int(dev["command_seq"] or 0) + 1
        cmd: dict[str, Any] = {
            "Id": next_seq,
            "Action": action,
            "Expires": datetime.now(timezone.utc).timestamp() + 120,
        }
        if clean_target:
            cmd["Target"] = clean_target
        cur.execute(
            "UPDATE devices SET command_json = %s, command_seq = %s WHERE id = %s",
            (json.dumps(cmd, ensure_ascii=False), next_seq, device_id),
        )
        if action in ("reset_round", "reset_today"):
            cached_status = json.loads(dev["status_json"]) if dev.get("status_json") else {}
            if cached_status:
                cached_status["Round"] = 0
                if action == "reset_today":
                    cached_status["Today"] = 0
                cur.execute(
                    "UPDATE devices SET status_json = %s WHERE id = %s",
                    (json.dumps(cached_status, ensure_ascii=False), device_id),
                )
            if action == "reset_today":
                china = timezone(timedelta(hours=8))
                today_str = datetime.now(china).strftime("%Y-%m-%d")
                cur.execute(
                    "UPDATE daily_usage SET game_seconds = 0, updated_at = %s WHERE device_id = %s AND stat_date = %s",
                    (utcnow(), device_id, today_str),
                )
        return cmd


def build_device_snapshot(device_row: dict[str, Any] | None, asset_rows: list[dict[str, Any]]) -> dict[str, Any]:
    policy = json.loads(device_row["policy_json"]) if (device_row and device_row.get("policy_json")) else {}
    command = json.loads(device_row["command_json"]) if (device_row and device_row.get("command_json")) else {}
    status = json.loads(device_row["status_json"]) if (device_row and device_row.get("status_json")) else {}
    now_ts = datetime.now(timezone.utc).timestamp()
    device_id = device_row["id"] if device_row else None
    transferring, mem_seen = get_device_live_state(device_id)
    effective_seen = max(float(status.get("seen", 0) or 0), mem_seen)
    online = bool(device_row) and (transferring or (effective_seen > 0 and (now_ts - effective_seen) < 45))
    latest = ""
    if effective_seen > 0:
        china = timezone(timedelta(hours=8))
        last_seen = datetime.fromtimestamp(effective_seen, china)
        latest = last_seen.strftime("%m-%d %H:%M:%S")
        if last_seen.date() != datetime.now(china).date():
            status.pop("Today", None)
    if not command:
        receipt = ""
    elif int(status.get("Command", 0)) >= int(command["Id"]):
        receipt = "上一条操作已收到"
    elif float(command["Expires"]) <= now_ts:
        receipt = "上次操作已过期，请重新发送。"
    elif transferring:
        receipt = "孩子电脑正在下载同步视频素材，当前章节下完后会自动执行指令。"
    else:
        receipt = "等待学习端接收，操作两分钟内有效。"

    if not device_row:
        sync = "未配对"
    elif not policy:
        sync = "未发布"
    elif int(status.get("Revision", -1)) == int(policy.get("Revision", 0)):
        sync = "已同步"
    else:
        sync = "待同步"

    library_revision = hashlib.sha256(
        "|".join(f"{r['sha256']}:{r['name']}" for r in asset_rows).encode("utf-8")
    ).hexdigest()

    return {
        "device_id": device_id,
        "device_name": device_row["name"] if device_row else "",
        "sync_paused": bool(device_row.get("sync_paused")) if device_row else False,
        "status": status,
        "latest": latest,
        "online": online,
        "transferring": transferring,
        "receipt": receipt,
        "sync": sync,
        "policy": policy,
        "library_revision": library_revision,
    }
