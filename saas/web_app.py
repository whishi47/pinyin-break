from __future__ import annotations

import csv
from datetime import timedelta
from functools import wraps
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
    session,
    url_for,
)

from .auth import authenticate_user, ensure_csrf_token, register_user, validate_csrf
from .config import Config, REPO_ROOT
from .db import Database, utcnow
from .plans import (
    KEY_PRESETS,
    KEY_TYPE_LABELS,
    MB,
    effective_entitlement,
    format_bytes,
    generate_license_keys,
    redeem_license_key,
)
from .services import (
    build_device_snapshot,
    create_pair_code,
    delete_user_asset,
    get_user_used_bytes,
    publish_device_policy,
    send_device_command,
    store_user_asset,
)
from .storage import StorageRouter
from .validators import HARD_MAX_VIDEO_BYTES, MODES, SUBJECTS


def _wants_json() -> bool:
    return request.headers.get("X-Requested-With") == "fetch" or "application/json" in request.headers.get("Accept", "")


def create_web_app(config: Config, db: Database, storage: StorageRouter, cert_fingerprint: str = "") -> Flask:
    saas_root = Path(__file__).resolve().parent
    app = Flask(
        "pinyin_break_saas",
        template_folder=str(saas_root / "templates"),
        static_folder=str(saas_root / "static"),
        static_url_path="/static",
    )
    app.secret_key = config.secret_key
    app.config.update(
        MAX_CONTENT_LENGTH=HARD_MAX_VIDEO_BYTES + 2 * 1024 * 1024,
        SESSION_COOKIE_HTTPONLY=True,
        SESSION_COOKIE_SAMESITE="Lax",
        SESSION_COOKIE_SECURE=config.cookie_secure,
        PERMANENT_SESSION_LIFETIME=timedelta(days=14),
    )

    app.jinja_env.filters["bytes"] = format_bytes

    @app.before_request
    def load_session_and_csrf():
        g.user = None
        g.entitlement = None
        user_id = session.get("user_id")
        if user_id:
            with db.connection() as cur:
                user = cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()
            if user and not user.get("disabled"):
                g.user = user
                g.entitlement = effective_entitlement(user)
            else:
                session.clear()
        g.csrf_token = ensure_csrf_token()
        if request.method == "POST":
            submitted = request.form.get("csrf") or request.headers.get("X-CSRF-Token") or ""
            if not validate_csrf(submitted):
                if _wants_json():
                    return jsonify(ok=False, error="安全校验已过期，请刷新页面重试。"), 403
                abort(403)

    @app.after_request
    def security_headers(response):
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
                return redirect(url_for("login"))
            if g.user.get("role") != "admin":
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

    # ---------- Auth & Public ----------

    @app.get("/login")
    def login():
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
        session.permanent = True
        session["user_id"] = user["id"]
        if user.get("role") == "admin" and request.form.get("next") == "admin":
            return redirect(url_for("admin_index"))
        return redirect(url_for("dashboard"))

    @app.get("/register")
    def register():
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

        session.permanent = True
        session["user_id"] = user["id"]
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

    # ---------- Parent Console ----------

    @app.get("/")
    @login_required
    def dashboard():
        selected = request.args.get("device", type=int)
        ctx = _load_parent_context(selected)
        return render_template("dashboard.html", **ctx)

    @app.get("/materials")
    @login_required
    def materials():
        ctx = _load_parent_context(request.args.get("device", type=int))
        return render_template("materials.html", **ctx)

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
            msg = "学习计划已发布！孩子端联网后将自动同步并缓存到本地。"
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
            msg = "指令已发送，孩子端两分钟内收到即执行。"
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
            receipt=ctx["receipt"],
            sync=ctx["sync"],
            library_revision=ctx["library_revision"],
            used_bytes=ctx["used_bytes"],
            quota_bytes=ctx["quota_bytes"],
            used_text=format_bytes(ctx["used_bytes"]),
            quota_text=format_bytes(ctx["quota_bytes"]),
        )

    # ---------- Simple Admin Console (/admin) ----------

    @app.get("/admin")
    @admin_required
    def admin_index():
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
    @admin_required
    def admin_keys():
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
    @admin_required
    def admin_users():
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
