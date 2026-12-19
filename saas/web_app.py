from __future__ import annotations

import csv
import secrets
from datetime import datetime, timedelta
from functools import wraps
import json
from pathlib import Path
from typing import Any

from flask import (
    Flask,
    abort,
    flash,
    g,
    jsonify,
    redirect,
    render_template,
    request,
    send_file,
    send_from_directory,
    session,
    url_for,
)

from . import mailer
from .auth import (
    admin_reset_password,
    authenticate_user,
    change_user_password,
    ensure_csrf_token,
    register_user,
    validate_csrf,
)
from .config import Config, REPO_ROOT
from .db import Database, parse_dt, utcnow
from .plans import (
    KEY_PRESETS,
    KEY_TYPE_LABELS,
    MB,
    TIER_SPECS,
    effective_entitlement,
    format_bytes,
    generate_license_keys,
    redeem_license_key,
)
from .release import get_release_manifest
from .services import (
    build_device_snapshot,
    create_pair_code,
    delete_user_asset,
    get_device_usage_history,
    get_store_settings,
    get_user_used_bytes,
    log_audit,
    publish_device_policy,
    save_store_settings,
    send_device_command,
    set_device_sync_paused,
    store_user_asset,
    store_user_zip_bundle,
)
from .storage import StorageRouter
from .validators import HARD_MAX_VIDEO_BYTES, MODES, SUBJECTS


def _wants_json() -> bool:
    return (
        request.path.startswith("/api/")
        or request.headers.get("X-Requested-With") == "fetch"
        or "application/json" in request.headers.get("Accept", "")
    )


def _format_dt(val: Any) -> str:
    if not val:
        return ""
    if hasattr(val, "strftime"):
        return val.strftime("%Y-%m-%d %H:%M")
    return str(val)[:16]


# 素材和操作记录按北京时间自然日筛选，数据库存 UTC，结束日期包含当天。
_CHINA_OFFSET = timedelta(hours=8)


def _filter_dates(where, params):
    start = request.args.get("start")
    end = request.args.get("end")
    if start and end and start > end:
        raise ValueError("日期范围无效")
    if start:
        where.append("created_at >= %s")
        params.append(datetime.strptime(start, "%Y-%m-%d") - _CHINA_OFFSET)
    if end:
        where.append("created_at < %s")
        params.append(datetime.strptime(end, "%Y-%m-%d") + timedelta(days=1) - _CHINA_OFFSET)


def _clamp_pagination() -> tuple[int, int]:
    page = max(1, request.args.get("page", type=int) or 1)
    page_size = min(100, max(1, request.args.get("page_size", type=int) or 10))
    return page, page_size


def create_web_app(config: Config, db: Database, storage: StorageRouter, cert_fingerprint: str = "") -> Flask:
    saas_root = Path(__file__).resolve().parent
    dist_dir = saas_root / "static" / "dist"
    app = Flask(
        "pinyin_break_saas",
        template_folder=str(saas_root / "templates"),
        static_folder=str(saas_root / "static"),
        static_url_path="/static",
    )
    app.secret_key = config.secret_key
    app.config.update(
        MAX_CONTENT_LENGTH=2 * 1024 * 1024 * 1024 + 4 * 1024 * 1024,
        SESSION_COOKIE_HTTPONLY=True,
        SESSION_COOKIE_SAMESITE="Lax",
        SESSION_COOKIE_SECURE=config.cookie_secure,
        PERMANENT_SESSION_LIFETIME=timedelta(days=14),
    )

    app.jinja_env.filters["bytes"] = format_bytes

    def _has_spa() -> bool:
        return (dist_dir / "index.html").is_file()

    def _serve_spa():
        return send_from_directory(dist_dir, "index.html")

    def _sign_in(user):
        session.permanent = True
        session["user_id"] = user["id"]
        session["password_stamp"] = mailer.digest(db, "session", user["password_hash"])

    @app.before_request
    def load_session_and_csrf():
        g.user = None
        g.entitlement = None
        user_id = session.get("user_id")
        if user_id:
            with db.connection() as cur:
                user = cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()
            if user and not user.get("disabled") and secrets.compare_digest(
                session.get("password_stamp", ""), mailer.digest(db, "session", user["password_hash"])
            ):
                g.user = user
                g.entitlement = effective_entitlement(user)
            else:
                session.clear()
        g.csrf_token = ensure_csrf_token()
        if request.method in ("POST", "PUT", "PATCH", "DELETE"):
            submitted = (
                request.headers.get("X-CSRF-Token")
                or request.form.get("csrf")
                or (request.get_json(silent=True) or {}).get("csrf")
                or ""
            )
            if not validate_csrf(submitted):
                if _wants_json():
                    return jsonify(ok=False, error="安全校验已过期，请刷新页面重试。"), 403
                abort(403)

    @app.after_request
    def security_headers(response):
        if not request.path.startswith("/static/dist/assets/"):
            response.headers["Cache-Control"] = "no-store"
        response.headers["X-Frame-Options"] = "DENY"
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["Referrer-Policy"] = "same-origin"
        return response

    @app.context_processor
    def inject_globals():
        return {
            "current_user": g.user,
            "entitlement": g.entitlement,
            "csrf": g.csrf_token,
            "subjects": SUBJECTS,
            "modes": MODES,
            "key_presets": KEY_PRESETS,
            "key_type_labels": KEY_TYPE_LABELS,
            "storage_mode": storage.active_name,
            "public_device_host": config.public_device_host,
            "device_port": config.device_port,
        }

    def login_required(fn):
        @wraps(fn)
        def wrapper(*args, **kwargs):
            if g.user is None:
                if _wants_json():
                    return jsonify(ok=False, error="请先登录。"), 401
                return redirect(url_for("login"))
            return fn(*args, **kwargs)

        return wrapper

    def admin_required(fn):
        @wraps(fn)
        def wrapper(*args, **kwargs):
            if g.user is None:
                if _wants_json():
                    return jsonify(ok=False, error="请先登录。"), 401
                return redirect(url_for("login"))
            if g.user.get("role") != "admin":
                if _wants_json():
                    return jsonify(ok=False, error="仅管理员可访问。"), 403
                abort(403)
            return fn(*args, **kwargs)

        return wrapper

    def _load_parent_context(selected_device_id: int | None = None) -> dict[str, Any]:
        user_id = g.user["id"]
        with db.connection() as cur:
            devices = cur.execute(
                "SELECT * FROM devices WHERE user_id = %s ORDER BY id ASC",
                (user_id,),
            ).fetchall()
            assets = cur.execute(
                "SELECT * FROM assets WHERE user_id = %s ORDER BY id ASC",
                (user_id,),
            ).fetchall()
            used_bytes = get_user_used_bytes(cur, user_id)

        active_device = None
        if devices:
            if selected_device_id is not None:
                active_device = next((d for d in devices if d["id"] == selected_device_id), None)
            if active_device is None:
                active_device = devices[0]

        snapshot = build_device_snapshot(active_device, assets)
        order = snapshot["policy"].get("Videos", []) if snapshot["policy"] else []
        ordered_assets = sorted(
            assets,
            key=lambda item: order.index(item["sha256"]) if item["sha256"] in order else len(order),
        )
        quota_bytes = g.entitlement.quota_bytes
        usage_pct = min(100, round(used_bytes * 100 / quota_bytes, 1)) if quota_bytes > 0 else 0
        full_pairing = (
            f"https://{config.public_device_host}:{config.device_port}|{cert_fingerprint}|{active_device['token']}"
            if active_device and cert_fingerprint
            else ""
        )
        return {
            "devices": devices,
            "active_device": active_device,
            "assets": ordered_assets,
            "used_bytes": used_bytes,
            "quota_bytes": quota_bytes,
            "usage_pct": usage_pct,
            "full_pairing": full_pairing,
            **snapshot,
        }

    def _serialize_user_me() -> dict[str, Any]:
        store = get_store_settings(db)
        release_version = get_release_manifest(config).get("Version", "")
        if g.user is None:
            return {
                "authenticated": False,
                "mail_enabled": mailer.enabled(db),
                "csrf": g.csrf_token,
                "storage_mode": storage.active_name,
                "release_version": release_version,
                "store": store,
            }
        with db.connection() as cur:
            address = cur.execute("SELECT email FROM account_emails WHERE user_id=%s", (g.user["id"],)).fetchone()
            used_bytes = get_user_used_bytes(cur, g.user["id"])
        ent = g.entitlement
        quota = ent.quota_bytes
        return {
            "authenticated": True,
            "mail_enabled": mailer.enabled(db),
            "csrf": g.csrf_token,
            "storage_mode": storage.active_name,
            "release_version": release_version,
            "store": store,
            "user": {
                "id": g.user["id"],
                "username": g.user["username"],
                "email": address["email"] if address else "",
                "role": g.user["role"],
                "used_bytes": used_bytes,
                "used_text": format_bytes(used_bytes),
                "usage_pct": min(100, round(used_bytes * 100 / quota, 1)) if quota > 0 else 0,
                "entitlement": ent.to_dict(),
            },
            "meta": {
                "subjects": [{"id": k, "label": v} for k, v in SUBJECTS.items()],
                "modes": [{"id": k, "label": v} for k, v in MODES.items()],
                "key_presets": [{"id": k, **v} for k, v in KEY_PRESETS.items()],
                "key_type_labels": KEY_TYPE_LABELS,
                "tiers": [{"id": k, **v} for k, v in TIER_SPECS.items()],
            },
        }

    # ==========================================================
    # REST JSON API v1 (Vue 3 + Element Plus Frontend)
    # ==========================================================

    @app.get("/api/v1/me")
    def api_v1_me():
        return jsonify(ok=True, **_serialize_user_me())

    @app.get("/api/v1/release")
    def api_v1_release():
        manifest = get_release_manifest(config)
        return jsonify(ok=True, release=manifest)

    @app.route("/api/v1/admin/mail", methods=["GET", "POST"])
    @admin_required
    def api_mail_settings():
        if request.method == "POST":
            try:
                mailer.configure(db, request.get_json(silent=True) or {})
            except ValueError as error:
                return jsonify(ok=False, error=str(error)), 400
            log_audit(db, g.user["id"], "mail_settings", "更新发件邮箱配置")
        return jsonify(ok=True, settings=mailer.public_settings(db))

    @app.post("/api/v1/admin/mail/test")
    @admin_required
    def api_mail_test():
        try:
            mailer.test_delivery(db)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        return jsonify(ok=True, message="测试邮件已发送至发件邮箱。")

    @app.post("/api/v1/auth/email-code")
    def api_mail_code():
        try:
            mailer.issue(db, request.get_json(silent=True) or {}, g.user["id"] if g.user else 0, request.remote_addr)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        return jsonify(ok=True, message="如邮箱符合条件，将收到验证码，10 分钟内有效。")

    @app.post("/api/v1/auth/bind")
    @login_required
    def api_mail_bind():
        try:
            mailer.consume(db, request.get_json(silent=True) or {}, "bind", g.user["id"])
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(db, g.user["id"], "bind_email", "绑定了验证邮箱")
        return jsonify(ok=True, message="邮箱已绑定。", **_serialize_user_me())

    @app.post("/api/v1/auth/reset")
    def api_mail_reset():
        try:
            mailer.consume(db, request.get_json(silent=True) or {}, "reset")
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        session.clear()
        return jsonify(ok=True, message="密码已重置，请重新登录。", csrf=ensure_csrf_token(), authenticated=False,
                       mail_enabled=mailer.enabled(db))

    @app.post("/api/v1/auth/login")
    def api_v1_login():
        data = request.get_json(silent=True) or request.form
        try:
            user = authenticate_user(db, data.get("username", ""), data.get("password", ""))
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        _sign_in(user)
        g.user = user
        g.entitlement = effective_entitlement(user)
        return jsonify(ok=True, **_serialize_user_me())

    @app.post("/api/v1/auth/register")
    def api_v1_register():
        data = request.get_json(silent=True) or request.form
        username = data.get("username", "")
        password = data.get("password", "")
        confirm = data.get("confirm", password)
        license_code = (data.get("license_code") or "").strip()
        if password != confirm:
            return jsonify(ok=False, error="两次输入的密码不一致。"), 400
        try:
            if data.get("email"):
                email = mailer.consume(db, data, "register")
                user = register_user(db, "family_" + secrets.token_hex(6), password, verified_email=email)
            else:
                user = register_user(db, username, password)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        _sign_in(user)
        g.user = user
        message = "注册成功！请输入卡密激活你的家庭控制台。"
        if license_code:
            try:
                message, ent = redeem_license_key(db, user["id"], license_code)
                g.entitlement = ent
            except ValueError as error:
                g.entitlement = effective_entitlement(user)
                message = f"账号已注册，但卡密兑换失败：{error}"
        else:
            g.entitlement = effective_entitlement(user)
        return jsonify(ok=True, message=message, **_serialize_user_me())

    @app.post("/api/v1/auth/logout")
    def api_v1_logout():
        session.clear()
        return jsonify(ok=True, message="已退出登录。")

    @app.post("/api/v1/auth/password")
    @login_required
    def api_v1_change_password():
        data = request.get_json(silent=True) or request.form
        old_pw = data.get("old_password", "")
        new_pw = data.get("new_password", "")
        confirm = data.get("confirm_password", new_pw)
        if new_pw != confirm:
            return jsonify(ok=False, error="两次输入的新密码不一致。"), 400
        try:
            updated = change_user_password(db, g.user["id"], old_pw, new_pw)
            session["password_stamp"] = mailer.digest(db, "session", updated)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(db, g.user["id"], "change_password", "修改了账号登录密码")
        return jsonify(ok=True, message="密码已修改成功。")

    @app.post("/api/v1/redeem")
    @login_required
    def api_v1_redeem():
        data = request.get_json(silent=True) or request.form
        code = data.get("code", "")
        try:
            message, ent = redeem_license_key(db, g.user["id"], code)
            g.entitlement = ent
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(db, g.user["id"], "redeem_key", f"兑换卡密：{message}")
        return jsonify(ok=True, message=message, **_serialize_user_me())

    @app.get("/api/v1/billing/history")
    @login_required
    def api_v1_billing_history():
        with db.connection() as cur:
            rows = cur.execute(
                """
                SELECT id, code, key_type, quota_bytes, duration_days, used_at
                  FROM license_keys
                 WHERE used_by_user_id = %s
                 ORDER BY used_at DESC, id DESC
                 LIMIT 50
                """,
                (g.user["id"],),
            ).fetchall()
        items = [
            {
                "id": r["id"],
                "code": r["code"],
                "key_type": r["key_type"],
                "key_type_label": KEY_TYPE_LABELS.get(r["key_type"], r["key_type"]),
                "quota_text": format_bytes(r["quota_bytes"]),
                "duration_days": r["duration_days"],
                "used_at": _format_dt(r["used_at"]),
            }
            for r in rows
        ]
        return jsonify(ok=True, items=items, store=get_store_settings(db))

    @app.get("/api/v1/dashboard")
    @login_required
    def api_v1_dashboard():
        selected = request.args.get("device", type=int)
        ctx = _load_parent_context(selected)
        devices_out = [
            {
                "id": d["id"],
                "name": d["name"],
                "policy_revision": d["policy_revision"],
                "last_seen_at": _format_dt(d["last_seen_at"]),
            }
            for d in ctx["devices"]
        ]
        assets_out = [
            {
                "id": a["id"],
                "sha256": a["sha256"],
                "name": a["name"],
                "kind": a["kind"],
                "size_bytes": a["size_bytes"],
                "size_text": format_bytes(a["size_bytes"]),
                "created_at": _format_dt(a["created_at"]),
            }
            for a in ctx["assets"]
        ]
        usage_history = get_device_usage_history(db, ctx["device_id"], days=7)
        with db.connection() as cur:
            recent_log_rows = cur.execute(
                "SELECT id, action, summary, created_at FROM audit_logs WHERE user_id = %s ORDER BY id DESC LIMIT 6",
                (g.user["id"],),
            ).fetchall()
        recent_logs = [
            {
                "id": r["id"],
                "action": r["action"],
                "summary": r["summary"],
                "created_at": _format_dt(r["created_at"]),
            }
            for r in recent_log_rows
        ]
        return jsonify(
            ok=True,
            devices=devices_out,
            device_id=ctx["device_id"],
            device_name=ctx["device_name"],
            sync_paused=ctx["sync_paused"],
            online=ctx["online"],
            transferring=ctx["transferring"],
            latest=ctx["latest"],
            status=ctx["status"],
            receipt=ctx["receipt"],
            sync=ctx["sync"],
            policy=ctx["policy"],
            library_revision=ctx["library_revision"],
            used_bytes=ctx["used_bytes"],
            used_text=format_bytes(ctx["used_bytes"]),
            quota_bytes=ctx["quota_bytes"],
            quota_text=format_bytes(ctx["quota_bytes"]),
            usage_pct=ctx["usage_pct"],
            assets=assets_out,
            usage_history=usage_history,
            recent_logs=recent_logs,
        )

    @app.post("/api/v1/devices/pair-code")
    @login_required
    def api_v1_pair_code():
        data = request.get_json(silent=True) or request.form
        raw_dev_id = data.get("device_id")
        device_id = int(raw_dev_id) if raw_dev_id not in (None, "", 0) else None
        device_name = data.get("device_name", "孩子的电脑")
        try:
            result = create_pair_code(db, g.user["id"], device_id=device_id, device_name=device_name)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(
            db,
            g.user["id"],
            "pair_code",
            f"为「{device_name}」生成了 8 位配对码",
            device_id=device_id,
        )
        return jsonify(ok=True, **result)

    class _JsonFormAdapter:
        def __init__(self, payload: dict[str, Any]):
            self._payload = payload

        def get(self, key: str, default=None):
            return self._payload.get(key, default)

        def getlist(self, key: str) -> list[str]:
            val = self._payload.get(key, [])
            if isinstance(val, list):
                return [str(x) for x in val]
            return [str(val)] if val else []

    @app.post("/api/v1/devices/<int:device_id>/publish")
    @login_required
    def api_v1_publish(device_id: int):
        payload = request.get_json(silent=True)
        form_like = _JsonFormAdapter(payload) if isinstance(payload, dict) else request.form
        try:
            policy = publish_device_policy(db, storage, g.user["id"], device_id, form_like)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        mode_name = MODES.get(policy["Mode"], policy["Mode"])
        subj_name = SUBJECTS.get(policy["Subject"], policy["Subject"])
        log_audit(
            db,
            g.user["id"],
            "publish_policy",
            f"发布学习计划（第 {policy['Revision']} 版）：游戏 {policy['Minutes']} 分钟 → {mode_name} / {subj_name}",
            device_id=device_id,
            detail=policy,
        )
        return jsonify(ok=True, message="学习计划已发布！学习端联网后自动同步。", policy=policy)

    @app.post("/api/v1/devices/<int:device_id>/command")
    @login_required
    def api_v1_command(device_id: int):
        data = request.get_json(silent=True) or request.form
        action = data.get("action", "")
        target = (data.get("target") or "").strip()
        try:
            cmd = send_device_command(db, g.user["id"], device_id, action, target=target)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        target_name = target.replace("\\", "/").split("/")[-1] if target else ""
        action_labels = {
            "start": "立即开始学习",
            "release": "结束本轮学习",
            "reset_round": "重置本轮游戏计时",
            "reset_today": "重置今日与本轮游戏计时",
            "add_game": f"将「{target_name}」加入游戏监测",
            "remove_game": f"将「{target_name}」移出游戏监测",
        }
        label = action_labels.get(action, action)
        log_audit(db, g.user["id"], "send_command", f"发送远程指令：{label}", device_id=device_id)
        return jsonify(ok=True, message=f"「{label}」指令已下发，学习端几秒内收到即生效。", command=cmd)

    @app.post("/api/v1/devices/<int:device_id>/sync-pause")
    @login_required
    def api_v1_sync_pause(device_id: int):
        data = request.get_json(silent=True) or request.form
        paused = bool(data.get("paused"))
        try:
            set_device_sync_paused(db, g.user["id"], device_id, paused)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        msg = "已立即中断并暂停该设备的视频素材同步（远程指令与游戏计时不受影响）。" if paused else "已恢复该设备的素材自动同步。"
        return jsonify(ok=True, message=msg, sync_paused=paused)

    @app.get("/api/v1/devices/<int:device_id>/usage")
    @login_required
    def api_v1_device_usage(device_id: int):
        days = request.args.get("days", type=int) or 7
        with db.connection() as cur:
            dev = cur.execute("SELECT id FROM devices WHERE id = %s AND user_id = %s", (device_id, g.user["id"])).fetchone()
        if dev is None:
            return jsonify(ok=False, error="设备不存在。"), 404
        return jsonify(ok=True, items=get_device_usage_history(db, device_id, days=days))

    @app.post("/api/v1/devices/<int:device_id>/rename")
    @login_required
    def api_v1_rename_device(device_id: int):
        data = request.get_json(silent=True) or request.form
        name = (data.get("name") or "").strip()[:64]
        if not name:
            return jsonify(ok=False, error="设备名称不能为空。"), 400
        with db.transaction() as cur:
            cur.execute("UPDATE devices SET name = %s WHERE id = %s AND user_id = %s", (name, device_id, g.user["id"]))
        log_audit(db, g.user["id"], "device_rename", f"将孩子设备改名为「{name}」", device_id=device_id)
        return jsonify(ok=True, message="设备名称已更新。")

    @app.delete("/api/v1/devices/<int:device_id>")
    @login_required
    def api_v1_delete_device(device_id: int):
        with db.transaction() as cur:
            dev = cur.execute("SELECT name FROM devices WHERE id = %s AND user_id = %s", (device_id, g.user["id"])).fetchone()
            cur.execute("DELETE FROM devices WHERE id = %s AND user_id = %s", (device_id, g.user["id"]))
        if dev:
            log_audit(db, g.user["id"], "device_unbind", f"解绑了孩子设备「{dev['name']}」", device_id=device_id)
        return jsonify(ok=True, message="设备已解绑。")

    # ---------- Plan Presets ----------

    @app.get("/api/v1/presets")
    @login_required
    def api_v1_presets():
        with db.connection() as cur:
            rows = cur.execute(
                "SELECT id, name, policy_json, created_at FROM plan_presets WHERE user_id = %s ORDER BY id DESC LIMIT 20",
                (g.user["id"],),
            ).fetchall()
        items = [
            {
                "id": r["id"],
                "name": r["name"],
                "policy": json.loads(r["policy_json"]),
                "created_at": _format_dt(r["created_at"]),
            }
            for r in rows
        ]
        return jsonify(ok=True, items=items)

    @app.post("/api/v1/presets")
    @login_required
    def api_v1_save_preset():
        data = request.get_json(silent=True) or {}
        name = (data.get("name") or "").strip()[:64]
        policy = data.get("policy")
        if not name:
            return jsonify(ok=False, error="请输入预设名称（例如：平时模式、周末模式）。"), 400
        if not isinstance(policy, dict):
            return jsonify(ok=False, error="预设内容无效。"), 400
        with db.transaction() as cur:
            cnt = int(cur.execute("SELECT COUNT(*) AS c FROM plan_presets WHERE user_id = %s", (g.user["id"],)).fetchone()["c"])
            if cnt >= 12:
                return jsonify(ok=False, error="最多保存 12 套学习计划预设。"), 400
            cur.execute(
                "INSERT INTO plan_presets (user_id, name, policy_json, created_at) VALUES (%s, %s, %s, %s)",
                (g.user["id"], name, json.dumps(policy, ensure_ascii=False), utcnow()),
            )
            preset_id = cur.lastrowid
        log_audit(db, g.user["id"], "preset_save", f"保存学习计划预设「{name}」")
        return jsonify(ok=True, message=f"已保存预设「{name}」。", id=preset_id)

    @app.delete("/api/v1/presets/<int:preset_id>")
    @login_required
    def api_v1_delete_preset(preset_id: int):
        with db.transaction() as cur:
            cur.execute("DELETE FROM plan_presets WHERE id = %s AND user_id = %s", (preset_id, g.user["id"]))
        return jsonify(ok=True, message="已删除预设。")

    # ---------- Parent Operation Audit Logs ----------

    @app.get("/api/v1/logs")
    @login_required
    def api_v1_logs():
        page, page_size = _clamp_pagination()
        action = request.args.get("action", "all")
        where = ["user_id = %s"]
        params: list[Any] = [g.user["id"]]
        keyword = request.args.get("keyword", "").strip()
        if keyword:
            where.append("summary LIKE %s")
            params.append(f"%{keyword}%")
        if action and action != "all":
            where.append("action = %s")
            params.append(action)
        try:
            _filter_dates(where, params)
        except (ValueError, OverflowError):
            return jsonify(ok=False, error="请选择有效的起止日期。"), 400
        where_sql = " AND ".join(where)
        offset = (page - 1) * page_size
        with db.connection() as cur:
            total = int(cur.execute(f"SELECT COUNT(*) AS c FROM audit_logs WHERE {where_sql}", params).fetchone()["c"])
            rows = cur.execute(
                f"SELECT id, device_id, action, summary, created_at FROM audit_logs WHERE {where_sql} ORDER BY id DESC LIMIT %s OFFSET %s",
                [*params, page_size, offset],
            ).fetchall()
        items = [
            {
                "id": r["id"],
                "device_id": r["device_id"],
                "action": r["action"],
                "summary": r["summary"],
                "created_at": _format_dt(parse_dt(r["created_at"]) + _CHINA_OFFSET),
            }
            for r in rows
        ]
        return jsonify(ok=True, items=items, total=total, page=page, page_size=page_size)

    @app.get("/api/v1/assets")
    @login_required
    def api_v1_assets():
        page, page_size = _clamp_pagination()
        kind = request.args.get("kind", "all")
        keyword = (request.args.get("keyword") or "").strip()
        where = ["user_id = %s"]
        params: list[Any] = [g.user["id"]]
        if kind in ("bank", "video"):
            where.append("kind = %s")
            params.append(kind)
        if keyword:
            where.append("name LIKE %s")
            params.append(f"%{keyword}%")
        try:
            _filter_dates(where, params)
        except (ValueError, OverflowError):
            return jsonify(ok=False, error="请选择有效的起止日期。"), 400
        where_sql = " AND ".join(where)
        offset = (page - 1) * page_size
        with db.connection() as cur:
            total = int(
                cur.execute(f"SELECT COUNT(*) AS c FROM assets WHERE {where_sql}", params).fetchone()["c"]
            )
            rows = cur.execute(
                f"SELECT * FROM assets WHERE {where_sql} ORDER BY id DESC LIMIT %s OFFSET %s",
                [*params, page_size, offset],
            ).fetchall()
            used_bytes = get_user_used_bytes(cur, g.user["id"])
        items = [
            {
                "id": r["id"],
                "sha256": r["sha256"],
                "name": r["name"],
                "kind": r["kind"],
                "size_bytes": r["size_bytes"],
                "size_text": format_bytes(r["size_bytes"]),
                "created_at": _format_dt(parse_dt(r["created_at"]) + _CHINA_OFFSET),
            }
            for r in rows
        ]
        quota_bytes = g.entitlement.quota_bytes
        return jsonify(
            ok=True,
            items=items,
            total=total,
            page=page,
            page_size=page_size,
            used_bytes=used_bytes,
            used_text=format_bytes(used_bytes),
            quota_bytes=quota_bytes,
            quota_text=format_bytes(quota_bytes),
            usage_pct=min(100, round(used_bytes * 100 / quota_bytes, 1)) if quota_bytes > 0 else 0,
        )

    @app.post("/api/v1/assets/upload")
    @login_required
    def api_v1_upload_asset():
        uploaded = request.files.get("file")
        if uploaded is None or not uploaded.filename:
            return jsonify(ok=False, error="请选择题库或视频文件。"), 400
        custom_name = (request.form.get("name") or uploaded.filename).strip()
        try:
            saved = store_user_asset(
                db=db,
                storage=storage,
                user_id=g.user["id"],
                stream=uploaded.stream,
                filename=custom_name,
                temp_dir=config.data_dir / "tmp",
            )
        except (ValueError, UnicodeError, csv.Error) as error:
            return jsonify(ok=False, error=str(error)), 400
        with db.connection() as cur:
            used_bytes = get_user_used_bytes(cur, g.user["id"])
        quota_bytes = g.entitlement.quota_bytes
        log_audit(db, g.user["id"], "upload_asset", f"上传素材「{saved['name']}」({format_bytes(saved['size_bytes'])})")
        return jsonify(
            ok=True,
            message=f"「{saved['name']}」上传成功。",
            asset={
                "id": saved["id"],
                "sha256": saved["sha256"],
                "name": saved["name"],
                "kind": saved["kind"],
                "size_bytes": saved["size_bytes"],
                "size_text": format_bytes(saved["size_bytes"]),
            },
            used_bytes=used_bytes,
            used_text=format_bytes(used_bytes),
            quota_bytes=quota_bytes,
            quota_text=format_bytes(quota_bytes),
        )

    @app.post("/api/v1/assets/upload-zip")
    @login_required
    def api_v1_upload_zip():
        uploaded = request.files.get("file")
        if uploaded is None or not uploaded.filename:
            return jsonify(ok=False, error="请选择 ZIP 压缩包文件。"), 400
        if not uploaded.filename.lower().endswith(".zip"):
            return jsonify(ok=False, error="仅支持 .zip 格式压缩包。"), 400
        try:
            result = store_user_zip_bundle(
                db=db,
                storage=storage,
                user_id=g.user["id"],
                stream=uploaded.stream,
                zip_filename=uploaded.filename,
                temp_dir=config.data_dir / "tmp",
            )
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        with db.connection() as cur:
            used_bytes = get_user_used_bytes(cur, g.user["id"])
        quota_bytes = g.entitlement.quota_bytes
        ok_n = len(result["succeeded"])
        fail_n = len(result["failed"])
        log_audit(
            db,
            g.user["id"],
            "upload_zip",
            f"导入压缩包「{result['zip_name']}」：成功 {ok_n} 项，失败 {fail_n} 项",
        )
        msg = f"压缩包解析完成：成功导入 {ok_n} 个素材" + (f"，{fail_n} 个失败" if fail_n else "")
        return jsonify(
            ok=True,
            message=msg,
            **result,
            used_bytes=used_bytes,
            used_text=format_bytes(used_bytes),
            quota_bytes=quota_bytes,
            quota_text=format_bytes(quota_bytes),
        )

    @app.delete("/api/v1/assets/<int:asset_id>")
    @login_required
    def api_v1_delete_asset(asset_id: int):
        try:
            name = delete_user_asset(db, storage, g.user["id"], asset_id)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(db, g.user["id"], "delete_asset", f"删除素材「{name}」并释放云存储空间")
        return jsonify(ok=True, message=f"已删除「{name}」，云存储空间已释放。")

    # ---------- Admin JSON API v1 ----------

    @app.get("/api/v1/admin/overview")
    @admin_required
    def api_v1_admin_overview():
        with db.connection() as cur:
            logical_bytes = int(cur.execute("SELECT COALESCE(SUM(size_bytes), 0) AS s FROM assets").fetchone()["s"])
            physical_bytes = int(
                cur.execute("SELECT COALESCE(SUM(size_bytes), 0) AS s FROM storage_blobs").fetchone()["s"]
            )
            stats = {
                "users_total": int(cur.execute("SELECT COUNT(*) AS c FROM users WHERE role = 'parent'").fetchone()["c"]),
                "users_active": int(
                    cur.execute(
                        "SELECT COUNT(*) AS c FROM users WHERE role = 'parent' AND (base_lifetime = 1 OR plan_tier != 'none')"
                    ).fetchone()["c"]
                ),
                "devices_total": int(cur.execute("SELECT COUNT(*) AS c FROM devices").fetchone()["c"]),
                "keys_unused": int(cur.execute("SELECT COUNT(*) AS c FROM license_keys WHERE status = 'unused'").fetchone()["c"]),
                "logical_bytes": logical_bytes,
                "logical_text": format_bytes(logical_bytes),
                "physical_bytes": physical_bytes,
                "physical_text": format_bytes(physical_bytes),
                "saved_text": format_bytes(max(0, logical_bytes - physical_bytes)),
            }
        return jsonify(ok=True, stats=stats, storage_mode=storage.active_name)

    @app.get("/api/v1/admin/keys")
    @admin_required
    def api_v1_admin_keys():
        page, page_size = _clamp_pagination()
        status = request.args.get("status", "all")
        key_type = request.args.get("key_type", "all")
        keyword = (request.args.get("keyword") or "").strip()
        where = ["1 = 1"]
        params: list[Any] = []
        if status in ("unused", "used", "revoked"):
            where.append("k.status = %s")
            params.append(status)
        if key_type in KEY_TYPE_LABELS:
            where.append("k.key_type = %s")
            params.append(key_type)
        if keyword:
            where.append("(k.code LIKE %s OR k.note LIKE %s OR u.username LIKE %s)")
            like = f"%{keyword}%"
            params.extend([like, like, like])
        where_sql = " AND ".join(where)
        offset = (page - 1) * page_size
        with db.connection() as cur:
            total = int(
                cur.execute(
                    f"SELECT COUNT(*) AS c FROM license_keys k LEFT JOIN users u ON u.id = k.used_by_user_id WHERE {where_sql}",
                    params,
                ).fetchone()["c"]
            )
            rows = cur.execute(
                f"""
                SELECT k.*, u.username AS used_by_username
                  FROM license_keys k
                  LEFT JOIN users u ON u.id = k.used_by_user_id
                 WHERE {where_sql}
                 ORDER BY k.id DESC
                 LIMIT %s OFFSET %s
                """,
                [*params, page_size, offset],
            ).fetchall()
        items = [
            {
                "id": r["id"],
                "code": r["code"],
                "key_type": r["key_type"],
                "key_type_label": KEY_TYPE_LABELS.get(r["key_type"], r["key_type"]),
                "quota_bytes": r["quota_bytes"],
                "quota_text": format_bytes(r["quota_bytes"]),
                "duration_days": r["duration_days"],
                "status": r["status"],
                "used_by_username": r["used_by_username"] or "",
                "used_at": _format_dt(r["used_at"]),
                "note": r["note"] or "",
                "created_at": _format_dt(r["created_at"]),
            }
            for r in rows
        ]
        return jsonify(ok=True, items=items, total=total, page=page, page_size=page_size)

    @app.post("/api/v1/admin/keys/generate")
    @admin_required
    def api_v1_admin_generate_keys():
        data = request.get_json(silent=True) or request.form
        preset_id = data.get("preset", "basic_lifetime")
        try:
            count = int(data.get("count", 1))
        except (TypeError, ValueError):
            return jsonify(ok=False, error="生成数量必须为整数。"), 400
        note = data.get("note", "")
        try:
            codes = generate_license_keys(db, preset_id, count, note=note, created_by_user_id=g.user["id"])
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        return jsonify(ok=True, message=f"成功生成 {len(codes)} 张卡密。", codes=codes)

    @app.post("/api/v1/admin/keys/<int:key_id>/revoke")
    @admin_required
    def api_v1_admin_revoke_key(key_id: int):
        with db.transaction() as cur:
            cur.execute("UPDATE license_keys SET status = 'revoked' WHERE id = %s AND status = 'unused'", (key_id,))
            changed = cur.rowcount
        if not changed:
            return jsonify(ok=False, error="仅未使用的卡密可以作废。"), 400
        return jsonify(ok=True, message="卡密已作废。")

    @app.get("/api/v1/admin/users")
    @admin_required
    def api_v1_admin_users():
        page, page_size = _clamp_pagination()
        keyword = (request.args.get("keyword") or "").strip()
        where = ["1 = 1"]
        params: list[Any] = []
        if keyword:
            where.append("u.username LIKE %s")
            params.append(f"%{keyword}%")
        where_sql = " AND ".join(where)
        offset = (page - 1) * page_size
        with db.connection() as cur:
            total = int(cur.execute(f"SELECT COUNT(*) AS c FROM users u WHERE {where_sql}", params).fetchone()["c"])
            rows = cur.execute(
                f"""
                SELECT u.*,
                       (SELECT COUNT(*) FROM devices d WHERE d.user_id = u.id) AS device_count,
                       (SELECT COALESCE(SUM(a.size_bytes), 0) FROM assets a WHERE a.user_id = u.id) AS used_bytes
                  FROM users u
                 WHERE {where_sql}
                 ORDER BY u.id DESC
                 LIMIT %s OFFSET %s
                """,
                [*params, page_size, offset],
            ).fetchall()
        now = utcnow()
        items = []
        for r in rows:
            ent = effective_entitlement(r, now)
            used = int(r["used_bytes"] or 0)
            items.append(
                {
                    "id": r["id"],
                    "username": r["username"],
                    "role": r["role"],
                    "disabled": bool(r["disabled"]),
                    "device_count": int(r["device_count"] or 0),
                    "used_bytes": used,
                    "used_text": format_bytes(used),
                    "custom_quota_mb": (int(r["custom_quota_bytes"]) // MB) if r["custom_quota_bytes"] is not None else None,
                    "created_at": _format_dt(r["created_at"]),
                    "entitlement": ent.to_dict(),
                }
            )
        return jsonify(ok=True, items=items, total=total, page=page, page_size=page_size)

    @app.post("/api/v1/admin/users/<int:target_id>/update")
    @admin_required
    def api_v1_admin_update_user(target_id: int):
        data = request.get_json(silent=True) or request.form
        now = utcnow()
        with db.transaction() as cur:
            target = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (target_id,)).fetchone()
            if target is None:
                return jsonify(ok=False, error="用户不存在。"), 404

            if "disabled" in data:
                if target["id"] == g.user["id"] and bool(data["disabled"]):
                    return jsonify(ok=False, error="不能停用当前登录的管理员账号。"), 400
                cur.execute("UPDATE users SET disabled = %s WHERE id = %s", (1 if data["disabled"] else 0, target_id))

            if "plan_tier" in data:
                tier = data["plan_tier"]
                if tier not in ("none", "basic", "pro", "plus"):
                    return jsonify(ok=False, error="无效的套餐档位。"), 400
                days = data.get("duration_days")
                if tier == "none":
                    cur.execute(
                        "UPDATE users SET plan_tier = 'none', base_lifetime = 0, plan_expires_at = NULL WHERE id = %s",
                        (target_id,),
                    )
                elif tier == "basic":
                    cur.execute(
                        "UPDATE users SET plan_tier = 'basic', base_lifetime = 1, plan_expires_at = NULL WHERE id = %s",
                        (target_id,),
                    )
                else:
                    expires = None if days in (None, "", 0, "0") else (now + timedelta(days=int(days)))
                    cur.execute(
                        "UPDATE users SET plan_tier = %s, base_lifetime = 1, plan_expires_at = %s WHERE id = %s",
                        (tier, expires, target_id),
                    )

            if "custom_quota_mb" in data:
                raw = data["custom_quota_mb"]
                if raw in (None, ""):
                    cur.execute("UPDATE users SET custom_quota_bytes = NULL WHERE id = %s", (target_id,))
                else:
                    try:
                        mb_val = int(raw)
                        if not 0 <= mb_val <= 1024 * 500:
                            raise ValueError
                    except ValueError:
                        return jsonify(ok=False, error="自定义空间需为 0–512000 的整数（MB）。"), 400
                    cur.execute("UPDATE users SET custom_quota_bytes = %s WHERE id = %s", (mb_val * MB, target_id))

        return jsonify(ok=True, message="用户信息已更新。")

    @app.post("/api/v1/admin/users/<int:target_id>/reset-password")
    @admin_required
    def api_v1_admin_reset_password(target_id: int):
        data = request.get_json(silent=True) or request.form
        new_pw = data.get("new_password", "")
        try:
            username = admin_reset_password(db, target_id, new_pw)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        log_audit(db, g.user["id"], "admin_reset_password", f"管理员重置了用户「{username}」的登录密码")
        return jsonify(ok=True, message=f"已重置用户「{username}」的密码。")

    @app.get("/api/v1/admin/settings")
    @admin_required
    def api_v1_admin_get_settings():
        return jsonify(ok=True, settings=get_store_settings(db))

    @app.post("/api/v1/admin/settings")
    @admin_required
    def api_v1_admin_save_settings():
        data = request.get_json(silent=True) or {}
        updated = save_store_settings(db, data)
        log_audit(db, g.user["id"], "admin_settings", "更新了商业定价、购卡指引与系统公告配置")
        return jsonify(ok=True, message="商业配置与系统公告已保存生效。", settings=updated)

    # ==========================================================
    # Public Downloads
    # ==========================================================

    @app.get("/download/setup")
    def download_setup():
        if config.installer_url:
            return redirect(config.installer_url, code=302)
        if not config.installer_path.is_file():
            abort(404)
        return send_file(config.installer_path, as_attachment=True, download_name="PinyinBreak-Setup.exe")

    @app.get("/templates/pinyin.csv")
    def download_pinyin_template():
        path = REPO_ROOT / "assets" / "template.csv"
        if not path.is_file():
            abort(404)
        return send_file(path, as_attachment=True, download_name="拼音题库模板.csv")

    @app.get("/templates/questions.csv")
    def download_questions_template():
        path = REPO_ROOT / "assets" / "questions.csv"
        if not path.is_file():
            abort(404)
        return send_file(path, as_attachment=True, download_name="通用问答模板.csv")

    # ==========================================================
    # Page Entrypoints (Serve Vue 3 + Element Plus SPA when built,
    # fallback to Jinja templates for legacy HTML tests)
    # ==========================================================

    @app.get("/login")
    def login():
        if _has_spa():
            return _serve_spa()
        if g.user is not None:
            return redirect(url_for("dashboard"))
        return render_template("auth.html", mode="login")

    @app.post("/login")
    def login_submit():
        try:
            user = authenticate_user(db, request.form.get("username", ""), request.form.get("password", ""))
        except ValueError as error:
            flash(str(error), "error")
            return render_template("auth.html", mode="login"), 400
        _sign_in(user)
        if user.get("role") == "admin" and request.form.get("next") == "admin":
            return redirect(url_for("admin_index"))
        return redirect(url_for("dashboard"))

    @app.get("/register")
    def register():
        if _has_spa():
            return _serve_spa()
        if g.user is not None:
            return redirect(url_for("dashboard"))
        return render_template("auth.html", mode="register")

    @app.post("/register")
    def register_submit():
        username = request.form.get("username", "")
        password = request.form.get("password", "")
        confirm = request.form.get("confirm", "")
        license_code = (request.form.get("license_code") or "").strip()
        if password != confirm:
            flash("两次输入的密码不一致。", "error")
            return render_template("auth.html", mode="register"), 400
        try:
            user = register_user(db, username, password)
        except ValueError as error:
            flash(str(error), "error")
            return render_template("auth.html", mode="register"), 400

        _sign_in(user)
        if license_code:
            try:
                msg, _ = redeem_license_key(db, user["id"], license_code)
                flash(msg, "success")
            except ValueError as error:
                flash(f"账号已注册成功，但卡密兑换失败：{error}", "error")
        else:
            flash("注册成功！请输入卡密激活你的家庭控制台。", "success")
        return redirect(url_for("dashboard"))

    @app.post("/logout")
    def logout():
        session.clear()
        flash("已退出登录。", "success")
        return redirect(url_for("login"))

    @app.get("/forgot")
    def forgot():
        return _serve_spa() if _has_spa() else redirect(url_for("login"))

    @app.get("/")
    @app.get("/dashboard")
    def dashboard():
        if _has_spa():
            return _serve_spa()
        if g.user is None:
            return redirect(url_for("login"))
        selected = request.args.get("device", type=int)
        ctx = _load_parent_context(selected)
        return render_template("dashboard.html", **ctx)

    @app.get("/materials")
    def materials():
        if _has_spa():
            return _serve_spa()
        if g.user is None:
            return redirect(url_for("login"))
        ctx = _load_parent_context(request.args.get("device", type=int))
        return render_template("materials.html", **ctx)

    @app.get("/logs")
    @app.get("/billing")
    def spa_parent_pages():
        if _has_spa():
            return _serve_spa()
        return redirect(url_for("dashboard"))

    @app.get("/admin/settings")
    def spa_admin_settings():
        if _has_spa():
            if g.user is not None and g.user.get("role") != "admin":
                abort(403)
            return _serve_spa()
        return redirect(url_for("admin_index"))

    @app.post("/redeem")
    @login_required
    def redeem():
        code = request.form.get("code", "")
        try:
            message, _ = redeem_license_key(db, g.user["id"], code)
            flash(message, "success")
        except ValueError as error:
            flash(str(error), "error")
        return redirect(url_for("dashboard"))

    @app.post("/devices/pair-code")
    @login_required
    def issue_pair_code():
        device_id = request.form.get("device_id", type=int)
        device_name = request.form.get("device_name", "孩子的电脑")
        try:
            result = create_pair_code(db, g.user["id"], device_id=device_id, device_name=device_name)
        except ValueError as error:
            return jsonify(ok=False, error=str(error)), 400
        return jsonify(ok=True, **result)

    @app.post("/devices/<int:device_id>/publish")
    @login_required
    def publish(device_id: int):
        try:
            publish_device_policy(db, storage, g.user["id"], device_id, request.form)
            msg = "学习计划已发布！学习端联网后将自动同步并缓存到本地。"
            if _wants_json():
                return jsonify(ok=True, message=msg)
            flash(msg, "success")
        except ValueError as error:
            if _wants_json():
                return jsonify(ok=False, error=str(error)), 400
            flash(str(error), "error")
        return redirect(url_for("dashboard", device=device_id))

    @app.post("/devices/<int:device_id>/command")
    @login_required
    def command(device_id: int):
        action = request.form.get("action", "")
        try:
            send_device_command(db, g.user["id"], device_id, action)
            msg = "指令已发送，学习端两分钟内收到即执行。"
            if _wants_json():
                return jsonify(ok=True, message=msg)
            flash(msg, "success")
        except ValueError as error:
            if _wants_json():
                return jsonify(ok=False, error=str(error)), 400
            flash(str(error), "error")
        return redirect(url_for("dashboard", device=device_id))

    @app.post("/devices/<int:device_id>/rename")
    @login_required
    def rename_device(device_id: int):
        name = (request.form.get("name") or "").strip()[:64]
        if not name:
            flash("设备名称不能为空。", "error")
            return redirect(url_for("dashboard", device=device_id))
        with db.transaction() as cur:
            cur.execute("UPDATE devices SET name = %s WHERE id = %s AND user_id = %s", (name, device_id, g.user["id"]))
        flash("设备名称已更新。", "success")
        return redirect(url_for("dashboard", device=device_id))

    @app.post("/devices/<int:device_id>/delete")
    @login_required
    def delete_device(device_id: int):
        with db.transaction() as cur:
            cur.execute("DELETE FROM devices WHERE id = %s AND user_id = %s", (device_id, g.user["id"]))
        flash("已解绑该孩子电脑，原设备将无法继续同步。", "success")
        return redirect(url_for("dashboard"))

    @app.post("/assets/upload")
    @login_required
    def upload_asset():
        uploaded = request.files.get("file")
        if uploaded is None or not uploaded.filename:
            if _wants_json():
                return jsonify(ok=False, error="请选择题库或视频文件。"), 400
            flash("请选择题库或视频文件。", "error")
            return redirect(url_for("materials"))
        try:
            saved = store_user_asset(
                db=db,
                storage=storage,
                user_id=g.user["id"],
                stream=uploaded.stream,
                filename=uploaded.filename,
                temp_dir=config.data_dir / "tmp",
            )
        except (ValueError, UnicodeError, csv.Error) as error:
            if _wants_json():
                return jsonify(ok=False, error=str(error)), 400
            flash(str(error), "error")
            return redirect(request.referrer or url_for("materials"))

        with db.connection() as cur:
            used_bytes = get_user_used_bytes(cur, g.user["id"])
        msg = f"「{saved['name']}」上传成功，已同步至云端素材库。"
        if _wants_json():
            return jsonify(
                ok=True,
                message=msg,
                asset={
                    "id": saved["id"],
                    "sha256": saved["sha256"],
                    "name": saved["name"],
                    "kind": saved["kind"],
                    "size_bytes": saved["size_bytes"],
                    "size_text": format_bytes(saved["size_bytes"]),
                },
                used_bytes=used_bytes,
                quota_bytes=g.entitlement.quota_bytes,
            )
        flash(msg, "success")
        return redirect(request.referrer or url_for("materials"))

    @app.post("/assets/<int:asset_id>/delete")
    @login_required
    def remove_asset(asset_id: int):
        try:
            name = delete_user_asset(db, storage, g.user["id"], asset_id)
            flash(f"已删除「{name}」，云存储空间已释放。", "success")
        except ValueError as error:
            flash(str(error), "error")
        return redirect(request.referrer or url_for("materials"))

    @app.get("/api/status")
    @login_required
    def api_status():
        selected = request.args.get("device", type=int)
        ctx = _load_parent_context(selected)
        return jsonify(
            ok=True,
            device_id=ctx["device_id"],
            device_name=ctx["device_name"],
            device_count=len(ctx["devices"]),
            status=ctx["status"],
            latest=ctx["latest"],
            online=ctx["online"],
            transferring=ctx["transferring"],
            receipt=ctx["receipt"],
            sync=ctx["sync"],
            library_revision=ctx["library_revision"],
            used_bytes=ctx["used_bytes"],
            quota_bytes=ctx["quota_bytes"],
            used_text=format_bytes(ctx["used_bytes"]),
            quota_text=format_bytes(ctx["quota_bytes"]),
        )

    # ---------- Legacy Admin Pages (serve SPA when built) ----------

    @app.get("/admin")
    def admin_index():
        if _has_spa():
            if g.user is not None and g.user.get("role") != "admin":
                abort(403)
            return _serve_spa()
        if g.user is None:
            return redirect(url_for("login"))
        if g.user.get("role") != "admin":
            abort(403)
        with db.connection() as cur:
            stats = {
                "users_total": cur.execute("SELECT COUNT(*) AS c FROM users WHERE role = 'parent'").fetchone()["c"],
                "users_active": cur.execute(
                    "SELECT COUNT(*) AS c FROM users WHERE role = 'parent' AND (base_lifetime = 1 OR plan_tier != 'none')"
                ).fetchone()["c"],
                "devices_total": cur.execute("SELECT COUNT(*) AS c FROM devices").fetchone()["c"],
                "keys_unused": cur.execute("SELECT COUNT(*) AS c FROM license_keys WHERE status = 'unused'").fetchone()["c"],
                "logical_bytes": int(cur.execute("SELECT COALESCE(SUM(size_bytes), 0) AS s FROM assets").fetchone()["s"]),
                "physical_bytes": int(
                    cur.execute("SELECT COALESCE(SUM(size_bytes), 0) AS s FROM storage_blobs").fetchone()["s"]
                ),
            }
            recent_keys = cur.execute(
                """
                SELECT k.*, u.username AS used_by_username
                  FROM license_keys k
                  LEFT JOIN users u ON u.id = k.used_by_user_id
                 ORDER BY k.id DESC
                 LIMIT 30
                """
            ).fetchall()
        generated = session.pop("last_generated_keys", [])
        return render_template("admin.html", tab="overview", stats=stats, keys=recent_keys, generated=generated)

    @app.post("/admin/keys/generate")
    @admin_required
    def admin_generate_keys():
        preset_id = request.form.get("preset", "basic_lifetime")
        count = request.form.get("count", type=int) or 1
        note = request.form.get("note", "")
        try:
            codes = generate_license_keys(db, preset_id, count, note=note, created_by_user_id=g.user["id"])
            session["last_generated_keys"] = codes
            flash(f"已成功生成 {len(codes)} 张卡密，可直接复制发放。", "success")
        except ValueError as error:
            flash(str(error), "error")
        return redirect(url_for("admin_index"))

    @app.get("/admin/keys")
    def admin_keys():
        if _has_spa():
            if g.user is not None and g.user.get("role") != "admin":
                abort(403)
            return _serve_spa()
        if g.user is None:
            return redirect(url_for("login"))
        if g.user.get("role") != "admin":
            abort(403)
        status_filter = request.args.get("status", "all")
        with db.connection() as cur:
            if status_filter in ("unused", "used", "revoked"):
                keys = cur.execute(
                    """
                    SELECT k.*, u.username AS used_by_username
                      FROM license_keys k
                      LEFT JOIN users u ON u.id = k.used_by_user_id
                     WHERE k.status = %s
                     ORDER BY k.id DESC
                     LIMIT 200
                    """,
                    (status_filter,),
                ).fetchall()
            else:
                keys = cur.execute(
                    """
                    SELECT k.*, u.username AS used_by_username
                      FROM license_keys k
                      LEFT JOIN users u ON u.id = k.used_by_user_id
                     ORDER BY k.id DESC
                     LIMIT 200
                    """
                ).fetchall()
        return render_template("admin.html", tab="keys", keys=keys, status_filter=status_filter, stats={}, generated=[])

    @app.post("/admin/keys/<int:key_id>/revoke")
    @admin_required
    def admin_revoke_key(key_id: int):
        with db.transaction() as cur:
            cur.execute("UPDATE license_keys SET status = 'revoked' WHERE id = %s AND status = 'unused'", (key_id,))
            changed = cur.rowcount
        if changed:
            flash("卡密已作废。", "success")
        else:
            flash("仅未使用的卡密可以作废。", "error")
        return redirect(request.referrer or url_for("admin_keys"))

    @app.get("/admin/users")
    def admin_users():
        if _has_spa():
            if g.user is not None and g.user.get("role") != "admin":
                abort(403)
            return _serve_spa()
        if g.user is None:
            return redirect(url_for("login"))
        if g.user.get("role") != "admin":
            abort(403)
        with db.connection() as cur:
            rows = cur.execute(
                """
                SELECT u.*,
                       (SELECT COUNT(*) FROM devices d WHERE d.user_id = u.id) AS device_count,
                       (SELECT COALESCE(SUM(a.size_bytes), 0) FROM assets a WHERE a.user_id = u.id) AS used_bytes
                  FROM users u
                 ORDER BY u.id DESC
                 LIMIT 200
                """
            ).fetchall()
        enriched = []
        now = utcnow()
        for row in rows:
            ent = effective_entitlement(row, now)
            enriched.append({**row, "entitlement": ent})
        return render_template("admin.html", tab="users", users=enriched, stats={}, keys=[], generated=[])

    @app.post("/admin/users/<int:target_id>/update")
    @admin_required
    def admin_update_user(target_id: int):
        action = request.form.get("action", "")
        with db.transaction() as cur:
            target = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (target_id,)).fetchone()
            if target is None:
                flash("用户不存在。", "error")
                return redirect(url_for("admin_users"))
            if action == "toggle_disabled":
                if target["id"] == g.user["id"]:
                    flash("不能停用当前登录的管理员账号。", "error")
                else:
                    next_val = 0 if target["disabled"] else 1
                    cur.execute("UPDATE users SET disabled = %s WHERE id = %s", (next_val, target_id))
                    flash("账号状态已更新。", "success")
            elif action == "grant_basic":
                next_tier = "basic" if target["plan_tier"] == "none" else target["plan_tier"]
                cur.execute(
                    "UPDATE users SET base_lifetime = 1, plan_tier = %s WHERE id = %s",
                    (next_tier, target_id),
                )
                flash(f"已为 {target['username']} 开通基础买断版（500 MB）。", "success")
            elif action == "set_quota":
                raw_mb = (request.form.get("custom_quota_mb") or "").strip()
                if raw_mb == "":
                    cur.execute("UPDATE users SET custom_quota_bytes = NULL WHERE id = %s", (target_id,))
                    flash(f"已恢复 {target['username']} 按套餐自动计算配额。", "success")
                else:
                    try:
                        mb_val = int(raw_mb)
                        if not 0 <= mb_val <= 1024 * 500:
                            raise ValueError
                    except ValueError:
                        flash("自定义空间需为 0–512000 的整数（MB）。", "error")
                        return redirect(url_for("admin_users"))
                    cur.execute("UPDATE users SET custom_quota_bytes = %s WHERE id = %s", (mb_val * MB, target_id))
                    flash(f"已将 {target['username']} 的总存储配额调整为 {mb_val} MB。", "success")
        return redirect(url_for("admin_users"))

    return app
