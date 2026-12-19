from __future__ import annotations

import base64
from datetime import timedelta
import hashlib
import io
import json
from pathlib import Path
import re
import tempfile

import pytest

from saas.app import build_apps
from saas.config import Config
from saas.db import utcnow
from saas.plans import MB, effective_entitlement


class FakeOssBucket:
    def __init__(self):
        self.objects: dict[str, bytes] = {}
        self.deleted: list[str] = []

    def put_object_from_file(self, key: str, filename: str, headers=None):
        self.objects[key] = Path(filename).read_bytes()

    def delete_object(self, key: str):
        self.deleted.append(key)
        self.objects.pop(key, None)

    def sign_url(self, method: str, key: str, expires: int, slash_safe: bool = True) -> str:
        return f"https://mock-bucket.oss-cn-shenzhen.aliyuncs.com/{key}?Expires={expires}&Signature=mock"


def _make_config(tmp_path: Path, storage_backend: str = "local", cdn_domain: str = "", cdn_auth_key: str = "") -> Config:
    data_dir = tmp_path / "data"
    data_dir.mkdir(parents=True, exist_ok=True)
    (data_dir / "blobs").mkdir(exist_ok=True)
    (data_dir / "tmp").mkdir(exist_ok=True)
    return Config(
        data_dir=data_dir,
        db_url=f"sqlite:///{(tmp_path / 'test.sqlite3').as_posix()}",
        mysql_host="127.0.0.1",
        mysql_port=3306,
        mysql_user="root",
        mysql_password="",
        mysql_database="pinyin_break_saas_test",
        mysql_create_db=False,
        secret_key="test-secret-key-fixed",
        web_host="127.0.0.1",
        web_port=18765,
        device_host="127.0.0.1",
        device_port=18766,
        public_device_host="8.138.196.29",
        cookie_secure=False,
        storage_backend=storage_backend,
        oss_endpoint="https://oss-cn-shenzhen.aliyuncs.com",
        oss_bucket="mock-bucket",
        oss_access_key_id="ak",
        oss_access_key_secret="sk",
        oss_prefix="blobs/",
        cdn_domain=cdn_domain,
        cdn_auth_key=cdn_auth_key,
        cdn_sign_ttl=900,
        installer_path=Path(__file__).resolve().parent.parent / "assets" / "PinyinBreak-Setup.exe",
        installer_url="",
        admin_username="boss",
        admin_password="BossPassword123!",
        cert_path=data_dir / "server.crt",
        key_path=data_dir / "server.key",
    )


def _get_csrf(client) -> str:
    data = client.get("/api/v1/me").get_json()
    assert data and data.get("csrf")
    return data["csrf"]


def _login(client, username: str, password: str):
    csrf = _get_csrf(client)
    res = client.post(
        "/api/v1/auth/login",
        json={"username": username, "password": password},
        headers={"X-CSRF-Token": csrf},
    )
    assert res.status_code == 200 and res.get_json()["ok"] is True
    return res.get_json()["csrf"]


def _register(client, username: str, password: str, license_code: str = ""):
    csrf = _get_csrf(client)
    res = client.post(
        "/api/v1/auth/register",
        json={
            "username": username,
            "password": password,
            "confirm": password,
            "license_code": license_code,
        },
        headers={"X-CSRF-Token": csrf},
    )
    assert res.status_code == 200 and res.get_json()["ok"] is True
    return res.get_json()["csrf"]


def test_full_saas_lifecycle_and_multitenant_isolation(tmp_path: Path):
    config = _make_config(tmp_path, storage_backend="local")
    db, storage, web_app, device_app, _, _, _ = build_apps(config)

    admin_client = web_app.test_client()
    parent_a = web_app.test_client()
    parent_b = web_app.test_client()
    dev_client = device_app.test_client()

    # 1. Admin logs in and generates 2 basic lifetime keys
    admin_csrf = _login(admin_client, "boss", "BossPassword123!")
    gen_res = admin_client.post(
        "/api/v1/admin/keys/generate",
        json={"preset": "basic_lifetime", "count": 2, "note": "电商测试"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()
    assert gen_res["ok"] is True and len(gen_res["codes"]) == 2
    code_a, code_b = gen_res["codes"][0], gen_res["codes"][1]

    # 2. Parent A registers without key -> blocked from pairing or uploading, blocked from /admin (403)
    csrf_a = _register(parent_a, "parent_a", "Pass123456")
    assert parent_a.get("/admin").status_code == 403
    pair_blocked = parent_a.post(
        "/devices/pair-code",
        data={"csrf": csrf_a, "device_name": "小明电脑"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert pair_blocked.status_code == 400

    # CSRF rejection check
    assert parent_a.post("/redeem", data={"csrf": "bad-token", "code": code_a}).status_code == 403

    # 3. Parent A redeems basic lifetime key -> gets 500MB quota, 100MB single file, 1 device
    redeem_res = parent_a.post(
        "/api/v1/redeem",
        json={"code": code_a},
        headers={"X-CSRF-Token": csrf_a},
    ).get_json()
    assert redeem_res["ok"] is True and "永久激活基础版" in redeem_res["message"]

    # 4. Parent B tries to reuse code_a -> rejected; uses code_b -> succeeds
    csrf_b = _register(parent_b, "parent_b", "Pass123456")
    reuse_res = parent_b.post(
        "/api/v1/redeem",
        json={"code": code_a},
        headers={"X-CSRF-Token": csrf_b},
    )
    assert reuse_res.status_code == 400 and "已被使用" in reuse_res.get_json()["error"]
    ok_b = parent_b.post(
        "/api/v1/redeem",
        json={"code": code_b},
        headers={"X-CSRF-Token": csrf_b},
    ).get_json()
    assert ok_b["ok"] is True and "永久激活基础版" in ok_b["message"]

    # 5. Cross-family deduplication + quota enforcement
    # Lower Parent A custom quota to 1 MB via DB to verify quota blocking quickly without writing 500 MB
    with db.transaction() as cur:
        user_a = cur.execute("SELECT id FROM users WHERE username = %s", ("parent_a",)).fetchone()
        cur.execute("UPDATE users SET custom_quota_bytes = %s WHERE id = %s", (1 * MB, user_a["id"]))

    video_payload = b"0" * (600 * 1024)  # 600 KB
    video_sha = hashlib.sha256(video_payload).hexdigest()
    up1 = parent_a.post(
        "/assets/upload",
        data={"csrf": csrf_a, "file": (io.BytesIO(video_payload), "lesson1.mp4")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up1.status_code == 200 and up1.get_json()["ok"] is True

    # Second 600 KB unique video exceeds 1 MB quota -> rejected
    video2 = b"1" * (600 * 1024)
    up2 = parent_a.post(
        "/assets/upload",
        data={"csrf": csrf_a, "file": (io.BytesIO(video2), "lesson2.mp4")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up2.status_code == 400
    assert "云存储空间不足" in up2.get_json()["error"]

    # Parent B uploads the exact same video_payload -> physical blob ref_count becomes 2
    up_b = parent_b.post(
        "/assets/upload",
        data={"csrf": csrf_b, "file": (io.BytesIO(video_payload), "shared-lesson.mp4")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up_b.status_code == 200
    with db.connection() as cur:
        blob = cur.execute("SELECT ref_count FROM storage_blobs WHERE sha256 = %s", (video_sha,)).fetchone()
        assert blob["ref_count"] == 2

    # 6. Pair devices for Parent A and Parent B, verify max_devices = 1 and strict tenant isolation
    pair_a = parent_a.post(
        "/devices/pair-code",
        data={"csrf": csrf_a, "device_name": "A的电脑"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    ).get_json()
    assert pair_a["ok"] is True
    token_a_res = dev_client.post("/pair", data=pair_a["code"])
    assert token_a_res.status_code == 200
    token_a = token_a_res.get_data(as_text=True)
    assert len(token_a) == 43

    # Pairing a 2nd device on basic plan (max_devices=1) fails
    pair_a2 = parent_a.post(
        "/devices/pair-code",
        data={"csrf": csrf_a, "device_name": "第二台"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert pair_a2.status_code == 400
    assert "最多绑定 1 台" in pair_a2.get_json()["error"]

    # Parent A uploads a private CSV bank that Parent B does NOT have
    csv_bytes = "汉字,拼音\n太阳,tai yang\n".encode("utf-8")
    csv_sha = hashlib.sha256(csv_bytes).hexdigest()
    up_csv = parent_a.post(
        "/assets/upload",
        data={"csrf": csrf_a, "file": (io.BytesIO(csv_bytes), "pinyin.csv")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up_csv.status_code == 200

    pair_b = parent_b.post(
        "/devices/pair-code",
        data={"csrf": csrf_b, "device_name": "B的电脑"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    ).get_json()
    token_b = dev_client.post("/pair", data=pair_b["code"]).get_data(as_text=True)

    # Device A can see & download csv_sha; Device B MUST get 404 on Parent A's private csv_sha
    lib_a = dev_client.get("/library", headers={"Authorization": f"Bearer {token_a}"}).get_json()["Assets"]
    assert any(a["id"] == csv_sha for a in lib_a)
    assert dev_client.get(f"/files/{csv_sha}", headers={"Authorization": f"Bearer {token_a}"}).status_code == 200
    assert dev_client.get(f"/files/{csv_sha}", headers={"Authorization": f"Bearer {token_b}"}).status_code == 404

    # 7. Publish policy & remote command, verify /sync receives them
    with db.connection() as cur:
        dev_a_id = cur.execute("SELECT id FROM devices WHERE token = %s", (token_a,)).fetchone()["id"]
    pub = parent_a.post(
        f"/devices/{dev_a_id}/publish",
        data={
            "csrf": csrf_a,
            "minutes": "25",
            "practice": "18",
            "mode": "Typing",
            "subject": "Pinyin",
            "bank": csv_sha,
        },
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert pub.status_code == 200 and pub.get_json()["ok"] is True

    cmd = parent_a.post(
        f"/devices/{dev_a_id}/command",
        data={"csrf": csrf_a, "action": "start"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert cmd.status_code == 200

    sync_res = dev_client.post(
        "/sync",
        headers={"Authorization": f"Bearer {token_a}"},
        json={"Today": 120, "Round": 60, "Revision": 0, "Command": 0, "Lesson": "None", "Game": "game.exe", "Timing": "playing"},
    )
    assert sync_res.status_code == 200
    sync_data = sync_res.get_json()
    assert sync_data["Policy"]["Minutes"] == 25
    assert sync_data["Policy"]["Bank"] == csv_sha
    assert sync_data["Command"]["Action"] == "start"

    # 8. Device upload respects quota & deduplicates cleanly
    child_csv = "题目,答案\n2+3=?,5\n".encode("utf-8")
    child_sha = hashlib.sha256(child_csv).hexdigest()
    enc_name = base64.urlsafe_b64encode("math.csv".encode("utf-8")).decode("ascii").rstrip("=")
    dev_up = dev_client.post(
        f"/upload/{child_sha}/{enc_name}",
        headers={"Authorization": f"Bearer {token_a}"},
        data=child_csv,
    )
    assert dev_up.status_code == 200 and dev_up.get_json()["Id"] == child_sha

    # 9. Deleting asset reduces ref_count; physical file deleted only when last family deletes it
    asset_a_id = up1.get_json()["asset"]["id"]
    asset_b_id = up_b.get_json()["asset"]["id"]
    parent_a.post(f"/assets/{asset_a_id}/delete", data={"csrf": csrf_a}, follow_redirects=True)
    assert (config.data_dir / "blobs" / video_sha).is_file()  # Parent B still references it
    parent_b.post(f"/assets/{asset_b_id}/delete", data={"csrf": csrf_b}, follow_redirects=True)
    assert not (config.data_dir / "blobs" / video_sha).is_file()  # Now physically deleted


def test_oss_cdn_storage_mode_and_302_download(tmp_path: Path):
    fake_bucket = FakeOssBucket()
    config = _make_config(
        tmp_path,
        storage_backend="oss",
        cdn_domain="https://cdn.example.com",
        cdn_auth_key="secret-cdn-key",
    )
    db, storage, web_app, device_app, _, _, _ = build_apps(config, oss_client=fake_bucket)

    admin_client = web_app.test_client()
    dev_client = device_app.test_client()
    csrf = _login(admin_client, "boss", "BossPassword123!")

    # Upload video -> goes straight into FakeOssBucket under blobs/<sha256>
    data = b"MP4DATA" * 100
    sha = hashlib.sha256(data).hexdigest()
    up = admin_client.post(
        "/assets/upload",
        data={"csrf": csrf, "file": (io.BytesIO(data), "course/ch1.mp4")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up.status_code == 200
    assert f"blobs/{sha}" in fake_bucket.objects

    # Pair device and fetch /files/<sha> -> returns 302 redirect to signed CDN URL
    pair = admin_client.post(
        "/devices/pair-code",
        data={"csrf": csrf, "device_name": "测试机"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    ).get_json()
    token = dev_client.post("/pair", data=pair["code"]).get_data(as_text=True)

    dl = dev_client.get(f"/files/{sha}", headers={"Authorization": f"Bearer {token}"})
    assert dl.status_code == 302
    loc = dl.headers["Location"]
    assert loc.startswith(f"https://cdn.example.com/blobs/{sha}?auth_key=")

    # Pausing sync must also block OSS/CDN 302 redirects
    with db.connection() as cur:
        dev_id = cur.execute("SELECT id FROM devices WHERE token = %s", (token,)).fetchone()["id"]
    assert admin_client.post(
        f"/api/v1/devices/{dev_id}/sync-pause",
        json={"paused": True},
        headers={"X-CSRF-Token": csrf},
    ).get_json()["sync_paused"] is True
    assert dev_client.get(f"/files/{sha}", headers={"Authorization": f"Bearer {token}"}).status_code == 503
    assert admin_client.post(
        f"/api/v1/devices/{dev_id}/sync-pause",
        json={"paused": False},
        headers={"X-CSRF-Token": csrf},
    ).get_json()["sync_paused"] is False

    # Deleting removes object from OSS bucket
    asset_id = up.get_json()["asset"]["id"]
    admin_client.post(f"/assets/{asset_id}/delete", data={"csrf": csrf}, follow_redirects=True)
    assert f"blobs/{sha}" in fake_bucket.deleted


def test_yearly_plan_expiry_downgrades_gracefully():
    now = utcnow()
    expired_user = {
        "plan_tier": "pro",
        "base_lifetime": 1,
        "plan_expires_at": now - timedelta(days=1),
        "addon_bytes": 0,
        "addon_expires_at": None,
        "custom_quota_bytes": None,
    }
    ent = effective_entitlement(expired_user, now)
    assert ent.active is True
    assert ent.tier == "basic"
    assert ent.quota_bytes == 500 * MB
    assert ent.expired_downgraded is True


def test_admin_revoke_key_and_oss_presigned_fallback(tmp_path: Path):
    fake_bucket = FakeOssBucket()
    config = _make_config(tmp_path, storage_backend="oss", cdn_domain="", cdn_auth_key="")
    db, storage, web_app, device_app, _, _, _ = build_apps(config, oss_client=fake_bucket)

    admin_client = web_app.test_client()
    parent = web_app.test_client()
    dev_client = device_app.test_client()
    admin_csrf = _login(admin_client, "boss", "BossPassword123!")

    # Generate 1 key and revoke it
    gen = admin_client.post(
        "/api/v1/admin/keys/generate",
        json={"preset": "pro_yearly", "count": 1, "note": "作废测试"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()
    code = gen["codes"][0]
    with db.connection() as cur:
        key_id = cur.execute("SELECT id FROM license_keys WHERE code = %s", (code,)).fetchone()["id"]
    rev = admin_client.post(
        f"/api/v1/admin/keys/{key_id}/revoke",
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()
    assert rev["ok"] is True and "已作废" in rev["message"]

    # Parent tries to redeem revoked key -> rejected
    p_csrf = _register(parent, "user_rev", "Pass123456")
    bad = parent.post("/api/v1/redeem", json={"code": code}, headers={"X-CSRF-Token": p_csrf})
    assert bad.status_code == 400 and "已作废" in bad.get_json()["error"]

    # Admin grants basic directly + sets custom quota
    with db.connection() as cur:
        uid = cur.execute("SELECT id FROM users WHERE username = %s", ("user_rev",)).fetchone()["id"]
    admin_client.post(
        f"/admin/users/{uid}/update",
        data={"csrf": admin_csrf, "action": "grant_basic"},
        follow_redirects=True,
    )
    admin_client.post(
        f"/admin/users/{uid}/update",
        data={"csrf": admin_csrf, "action": "set_quota", "custom_quota_mb": "1024"},
        follow_redirects=True,
    )
    with db.connection() as cur:
        u_row = cur.execute("SELECT * FROM users WHERE id = %s", (uid,)).fetchone()
    assert effective_entitlement(u_row).quota_bytes == 1024 * MB

    # Without CDN_DOMAIN, OSS download redirects to OSS presigned URL
    payload = b"VIDEO" * 64
    sha = hashlib.sha256(payload).hexdigest()
    up = parent.post(
        "/assets/upload",
        data={"csrf": p_csrf, "file": (io.BytesIO(payload), "demo.mp4")},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    )
    assert up.status_code == 200
    pair = parent.post(
        "/devices/pair-code",
        data={"csrf": p_csrf, "device_name": "测试机"},
        headers={"X-Requested-With": "fetch", "Accept": "application/json"},
    ).get_json()
    token = dev_client.post("/pair", data=pair["code"]).get_data(as_text=True)
    dl = dev_client.get(f"/files/{sha}", headers={"Authorization": f"Bearer {token}"})
    assert dl.status_code == 302
    assert dl.headers["Location"].startswith(f"https://mock-bucket.oss-cn-shenzhen.aliyuncs.com/blobs/{sha}?Expires=")


def test_storage_addon_activates_base_and_pagination_and_transfer_online(tmp_path: Path):
    from saas.services import begin_device_transfer, end_device_transfer

    config = _make_config(tmp_path, storage_backend="local")
    db, storage, web_app, device_app, _, _, _ = build_apps(config)
    admin_client = web_app.test_client()
    parent = web_app.test_client()
    dev_client = device_app.test_client()

    # Admin defaults to permanent Plus entitlement
    admin_csrf = _login(admin_client, "boss", "BossPassword123!")
    me_admin = admin_client.get("/api/v1/me").get_json()
    assert me_admin["user"]["entitlement"]["tier"] == "plus"
    assert me_admin["user"]["entitlement"]["max_devices"] == 3

    # Brand new user directly redeems +5GB storage addon -> automatically activates base + 512MB single file
    gen = admin_client.post(
        "/api/v1/admin/keys/generate",
        json={"preset": "addon_5g_yearly", "count": 1, "note": "一步激活测试"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()
    addon_code = gen["codes"][0]
    p_csrf = _register(parent, "direct_addon", "Pass123456", license_code=addon_code)
    me_p = parent.get("/api/v1/me").get_json()
    ent = me_p["user"]["entitlement"]
    assert ent["active"] is True
    assert ent["base_lifetime"] is True
    assert ent["single_file_limit_bytes"] == 512 * MB

    # Upload 3 assets and verify /api/v1/assets pagination
    for i in range(3):
        content = f"汉字,拼音\n第{i}课,di yi ke\n".replace(str(i), ["一", "二", "三"][i]).encode("utf-8")
        r = parent.post(
            "/api/v1/assets/upload",
            data={"csrf": p_csrf, "file": (io.BytesIO(content), f"bank_{i}.csv")},
            headers={"X-CSRF-Token": p_csrf},
        )
        assert r.status_code == 200
    assert parent.get("/api/v1/assets?start=2025-12-01&end=2025-11-01").status_code == 400
    assert parent.get("/api/v1/assets?end=2000-01-01").get_json()["total"] == 0
    page1 = parent.get("/api/v1/assets?page=1&page_size=2").get_json()
    page2 = parent.get("/api/v1/assets?page=2&page_size=2").get_json()
    assert page1["total"] == 3 and len(page1["items"]) == 2
    assert page2["total"] == 3 and len(page2["items"]) == 1

    # Pair device and verify active file transfer keeps device marked online + transferring
    pair = parent.post(
        "/api/v1/devices/pair-code",
        json={"device_name": "客厅电脑"},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()
    token = dev_client.post("/pair", data=pair["code"]).get_data(as_text=True)
    with db.connection() as cur:
        dev_id = cur.execute("SELECT id FROM devices WHERE token = %s", (token,)).fetchone()["id"]
    begin_device_transfer(dev_id)
    try:
        dash = parent.get(f"/api/v1/dashboard?device={dev_id}").get_json()
        assert dash["online"] is True
        assert dash["transferring"] is True
    finally:
        end_device_transfer(dev_id)

    # Admin keys & users pagination endpoints work
    k_page = admin_client.get("/api/v1/admin/keys?page=1&page_size=5").get_json()
    u_page = admin_client.get("/api/v1/admin/users?page=1&page_size=5").get_json()
    assert k_page["ok"] is True and k_page["total"] >= 1
    assert u_page["ok"] is True and u_page["total"] >= 2

    # Release manifest & unauthenticated child self-update download endpoints work with valid SHA-256
    rel = dev_client.get("/release")
    assert rel.status_code == 200
    rel_data = rel.get_json()
    # 以学习端构建版本核对两个入口，避免只比较同一份发布清单。
    app_config = Path(__file__).resolve().parents[1] / "child-tauri/src-tauri/tauri.conf.json"
    version = json.loads(app_config.read_text(encoding="utf-8"))["version"]
    assert rel_data["Version"] == version
    assert len(rel_data["Sha256"]) == 64 and rel_data["Size"] > 0
    dl_exe = dev_client.get("/download/setup")
    assert dl_exe.status_code == 200
    assert hashlib.sha256(dl_exe.data).hexdigest() == rel_data["Sha256"]

    web_rel = parent.get("/api/v1/release").get_json()
    assert web_rel["ok"] is True and web_rel["release"]["Version"] == version


def test_zip_upload_sync_pause_logs_usage_presets_passwords_and_store(tmp_path: Path):
    import zipfile

    config = _make_config(tmp_path, storage_backend="local")
    db, storage, web_app, device_app, _, _, _ = build_apps(config)
    admin = web_app.test_client()
    parent = web_app.test_client()
    dev_client = device_app.test_client()

    admin_csrf = _login(admin, "boss", "BossPassword123!")
    gen = admin.post(
        "/api/v1/admin/keys/generate",
        json={"preset": "plus_yearly", "count": 1, "note": "全功能测试"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()
    p_csrf = _register(parent, "full_parent", "OldPass123", license_code=gen["codes"][0])

    # 1. ZIP bundle upload (2 videos + 1 csv + __MACOSX noise)
    zbuf = io.BytesIO()
    with zipfile.ZipFile(zbuf, "w") as zf:
        zf.writestr("英语课/01_hello.mp4", b"MP4-ONE" * 100)
        zf.writestr("英语课/02_world.mp4", b"MP4-TWO" * 100)
        zf.writestr("英语课/words.csv", "题目,答案\napple,苹果\n".encode("utf-8"))
        zf.writestr("__MACOSX/._hidden.mp4", b"NOISE")
        zf.writestr("readme.txt", b"ignored")
    zbuf.seek(0)
    zres = parent.post(
        "/api/v1/assets/upload-zip",
        data={"csrf": p_csrf, "file": (zbuf, "英语全套.zip")},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()
    assert zres["ok"] is True
    assert len(zres["succeeded"]) == 3
    assert len(zres["failed"]) == 0
    assert zres["skipped_count"] >= 2

    # 2. Pair device, sync usage stats, pause sync -> /library empty & /files 503 -> resume restores
    pair = parent.post(
        "/api/v1/devices/pair-code",
        json={"device_name": "书房电脑"},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()
    token = dev_client.post("/pair", data=pair["code"]).get_data(as_text=True)
    with db.connection() as cur:
        dev_id = cur.execute("SELECT id FROM devices WHERE token = %s", (token,)).fetchone()["id"]
    first_sha = dev_client.get("/library", headers={"Authorization": f"Bearer {token}"}).get_json()["Assets"][0]["id"]

    # Sync reports game time + lesson trigger
    assert dev_client.post(
        "/sync",
        headers={"Authorization": f"Bearer {token}"},
        json={"Today": 600, "Round": 300, "Revision": 0, "Command": 0, "Lesson": "Typing", "Game": "game.exe", "Timing": "playing"},
    ).status_code == 200
    usage = parent.get(f"/api/v1/devices/{dev_id}/usage?days=7").get_json()
    assert usage["ok"] is True and len(usage["items"]) == 7
    assert usage["items"][-1]["game_seconds"] == 600 and usage["items"][-1]["lesson_count"] == 1

    # Pause sync
    p_pause = parent.post(
        f"/api/v1/devices/{dev_id}/sync-pause",
        json={"paused": True},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()
    assert p_pause["ok"] is True and p_pause["sync_paused"] is True
    lib_paused = dev_client.get("/library", headers={"Authorization": f"Bearer {token}"}).get_json()
    assert lib_paused["Assets"] == [] and lib_paused["Paused"] is True
    assert dev_client.get(f"/files/{first_sha}", headers={"Authorization": f"Bearer {token}"}).status_code == 503

    # Resume sync
    assert parent.post(
        f"/api/v1/devices/{dev_id}/sync-pause",
        json={"paused": False},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()["sync_paused"] is False
    assert len(dev_client.get("/library", headers={"Authorization": f"Bearer {token}"}).get_json()["Assets"]) == 3
    assert dev_client.get(f"/files/{first_sha}", headers={"Authorization": f"Bearer {token}"}).status_code == 200

    # 3. Plan presets save / list / delete
    pre = parent.post(
        "/api/v1/presets",
        json={"name": "周末模式", "policy": {"mode": "Typing", "minutes": 45, "practice": 18, "subject": "Pinyin"}},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()
    assert pre["ok"] is True
    pre_list = parent.get("/api/v1/presets").get_json()["items"]
    assert any(p["name"] == "周末模式" for p in pre_list)
    assert parent.delete(f"/api/v1/presets/{pre['id']}", headers={"X-CSRF-Token": p_csrf}).get_json()["ok"] is True

    # 4. Operation audit logs + billing history
    logs = parent.get("/api/v1/logs?page=1&page_size=20").get_json()
    assert logs["ok"] is True and logs["total"] >= 4
    actions = {item["action"] for item in logs["items"]}
    assert {"upload_zip", "sync_pause", "sync_resume", "preset_save"}.issubset(actions)

    bh = parent.get("/api/v1/billing/history").get_json()
    assert bh["ok"] is True and len(bh["items"]) == 1

    # 5. Password change + admin password reset
    assert parent.post(
        "/api/v1/auth/password",
        json={"old_password": "OldPass123", "new_password": "NewPass456", "confirm_password": "NewPass456"},
        headers={"X-CSRF-Token": p_csrf},
    ).get_json()["ok"] is True

    with db.connection() as cur:
        uid = cur.execute("SELECT id FROM users WHERE username = %s", ("full_parent",)).fetchone()["id"]
    assert admin.post(
        f"/api/v1/admin/users/{uid}/reset-password",
        json={"new_password": "ResetPass789"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()["ok"] is True

    fresh_client = web_app.test_client()
    _login(fresh_client, "full_parent", "ResetPass789")

    # 6. Admin commercial storefront & announcement settings
    assert admin.post(
        "/api/v1/admin/settings",
        json={"announcement": "国庆特惠：进阶版立减 10 元", "price_pro": "¥39 / 年", "buy_url": "https://shop.example.com"},
        headers={"X-CSRF-Token": admin_csrf},
    ).get_json()["ok"] is True
    me = fresh_client.get("/api/v1/me").get_json()
    assert me["store"]["announcement"] == "国庆特惠：进阶版立减 10 元"
    assert me["store"]["price_pro"] == "¥39 / 年"
    assert me["release_version"]


def test_midnight_rollover_daily_usage_with_clock_skew(tmp_path: Path):
    from datetime import datetime, timezone
    from saas.services import record_daily_usage

    config = _make_config(tmp_path, storage_backend="local")
    db, _, _, _, _, _, _ = build_apps(config)
    china = timezone(timedelta(hours=8))

    with db.transaction() as cur:
        t_just_after = datetime(2026, 12, 18, 0, 0, 1, tzinfo=china)
        record_daily_usage(cur, 99, 362, "None", client_date=None, now_china=t_just_after)
        t_rollover = datetime(2026, 12, 18, 0, 0, 6, tzinfo=china)
        record_daily_usage(cur, 99, 5, "None", client_date=None, now_china=t_rollover)
        row = cur.execute(
            "SELECT game_seconds FROM daily_usage WHERE device_id = %s AND stat_date = %s",
            (99, "2026-12-18"),
        ).fetchone()
        assert row["game_seconds"] == 5

        record_daily_usage(cur, 100, 400, "None", client_date="2026-12-17", now_china=t_just_after)
        record_daily_usage(cur, 100, 12, "None", client_date="2026-12-18", now_china=t_rollover)
        r17 = cur.execute(
            "SELECT game_seconds FROM daily_usage WHERE device_id = %s AND stat_date = %s",
            (100, "2026-12-17"),
        ).fetchone()
        r18 = cur.execute(
            "SELECT game_seconds FROM daily_usage WHERE device_id = %s AND stat_date = %s",
            (100, "2026-12-18"),
        ).fetchone()
        assert r17["game_seconds"] == 400
        assert r18["game_seconds"] == 12





def test_mail_signup_recovery_and_legacy_binding(tmp_path, monkeypatch):
    import queue
    import re
    from saas import mailer

    config = _make_config(tmp_path)
    db, _, web, *_ = build_apps(config)
    admin, legacy, family, guest = (web.test_client() for _ in range(4))
    arrivals = queue.Queue()
    monkeypatch.setattr(mailer, "deliver", lambda cfg, address, subject, body: arrivals.put((address, body)))

    def post(client, path, **body):
        return client.post("/api/v1/" + path, json=body, headers={"X-CSRF-Token": _get_csrf(client)})

    def issue(client, purpose, email):
        response = post(client, "auth/email-code", email=email, purpose=purpose)
        assert response.status_code == 200
        receiver, body = arrivals.get(timeout=3)
        assert receiver == email.lower()
        return re.search(r"\d{6}", body).group()

    _register(legacy, "legacy", "old-password")
    assert post(legacy, "admin/mail").status_code == 403
    assert post(guest, "auth/email-code", purpose="reset", email="n@example.org").status_code == 400
    _login(admin, config.admin_username, config.admin_password)
    settings = dict(host="smtp.example.org", port=465, sender="from@example.org", enabled=True)
    result = post(admin, "admin/mail", password="test-only-pass", **settings)
    assert result.get_json()["settings"] == settings
    assert post(admin, "admin/mail", **settings).status_code == 200
    assert post(admin, "admin/mail", **{**settings, "host": "other.example.org"}).status_code == 400
    with db.connection() as cur:
        assert "test-only-pass" not in cur.execute("SELECT payload FROM smtp_settings").fetchone()["payload"]
    assert post(admin, "admin/mail/test").status_code == 200
    assert arrivals.get(timeout=2)[0] == settings["sender"]
    email = "Family@example.org"
    code = issue(family, "register", email)
    assert post(family, "auth/email-code", purpose="register", email=email).status_code == 400
    wrong = "111111" if code != "111111" else "222222"
    assert post(family, "auth/register", email=email, code=wrong, password="first-pass").status_code == 400
    created = post(family, "auth/register", email=email, code=code, password="first-pass").get_json()
    assert created["user"]["email"] == email.lower()
    assert post(guest, "auth/reset", email=email, code=code, password="second-pass").status_code == 400
    assert post(guest, "auth/email-code", email="unknown@example.org", purpose="reset").status_code == 200
    code = issue(guest, "reset", email)
    assert post(guest, "auth/reset", email=email, code=code, password="second-pass").status_code == 200
    assert post(guest, "auth/reset", email=email, code=code, password="replay").status_code == 400
    assert not family.get("/api/v1/me").get_json()["authenticated"]
    assert post(guest, "auth/login", username=email, password="first-pass").status_code == 400
    _login(guest, email, "second-pass")
    email = "legacy@example.org"
    code = issue(legacy, "bind", email)
    assert post(legacy, "auth/bind", email=email, code=code, password="bad").status_code == 400
    assert post(legacy, "auth/bind", email=email, code=code, password="old-password").status_code == 200
    records = legacy.get("/api/v1/logs", query_string={"keyword": "验证邮箱", "action": "bind_email"}).get_json()
    assert records["total"] == 1
    assert legacy.get("/api/v1/logs?start=invalid").status_code == 400
    _login(web.test_client(), email, "old-password")
    _login(web.test_client(), "legacy", "old-password")
    code = issue(legacy, "reset", email)
    for _ in range(mailer.MAX_ATTEMPTS):
        wrong = "111111" if code != "111111" else "222222"
        assert post(guest, "auth/reset", email=email, code=wrong, password="blocked").status_code == 400
    assert post(guest, "auth/reset", email=email, code=code, password="blocked").status_code == 400
    with db.transaction() as cur:
        cur.execute("UPDATE mail_codes SET sent=0")
    code = issue(legacy, "reset", email)
    with db.transaction() as cur:
        cur.execute("UPDATE mail_codes SET sent=0")
    assert post(guest, "auth/reset", email=email, code=code, password="expired").status_code == 400
    code = issue(legacy, "reset", email)
    assert post(legacy, "auth/password", old_password="old-password", new_password="fresh-pass").status_code == 200
    assert legacy.get("/api/v1/me").get_json()["authenticated"]
    assert post(guest, "auth/reset", email=email, code=code, password="stale-pass").status_code == 400


def test_remote_and_local_game_timer_reset(tmp_path: Path):
    config = _make_config(tmp_path, storage_backend="local")
    db, _, web_app, device_app, _, _, _ = build_apps(config)
    admin = web_app.test_client()
    dev_client = device_app.test_client()
    csrf = _login(admin, "boss", "BossPassword123!")

    pair = admin.post(
        "/api/v1/devices/pair-code",
        json={"device_name": "客厅电脑"},
        headers={"X-CSRF-Token": csrf},
    ).get_json()
    token = dev_client.post("/pair", data=pair["code"]).get_data(as_text=True)
    with db.connection() as cur:
        dev_id = cur.execute("SELECT id FROM devices WHERE token = %s", (token,)).fetchone()["id"]

    # Initial game play reported
    assert dev_client.post(
        "/sync",
        headers={"Authorization": f"Bearer {token}"},
        json={"Today": 1200, "Round": 600, "Revision": 0, "Command": 0, "Lesson": "None", "Game": "LordGame.exe", "Timing": "playing", "TimerReset": 0},
    ).status_code == 200
    assert admin.get(f"/api/v1/devices/{dev_id}/usage?days=1").get_json()["items"][-1]["game_seconds"] == 1200

    # 1. Parent sends reset_round -> cached Round becomes 0, Today preserved, command queued
    r1 = admin.post(
        f"/api/v1/devices/{dev_id}/command",
        json={"action": "reset_round"},
        headers={"X-CSRF-Token": csrf},
    )
    assert r1.status_code == 200 and r1.get_json()["command"]["Action"] == "reset_round"
    dash1 = admin.get(f"/api/v1/dashboard?device={dev_id}").get_json()
    assert dash1["status"]["Round"] == 0 and dash1["status"]["Today"] == 1200

    # 2. Parent sends reset_today -> Today/Round & daily_usage immediately reset to 0
    r2 = admin.post(
        f"/api/v1/devices/{dev_id}/command",
        json={"action": "reset_today"},
        headers={"X-CSRF-Token": csrf},
    )
    assert r2.status_code == 200 and r2.get_json()["command"]["Action"] == "reset_today"
    dash2 = admin.get(f"/api/v1/dashboard?device={dev_id}").get_json()
    assert dash2["status"]["Today"] == 0 and dash2["status"]["Round"] == 0
    assert admin.get(f"/api/v1/devices/{dev_id}/usage?days=1").get_json()["items"][-1]["game_seconds"] == 0

    # 3. Child plays again then parent resets locally on child PC (TimerReset increments 0 -> 1)
    assert dev_client.post(
        "/sync",
        headers={"Authorization": f"Bearer {token}"},
        json={"Today": 900, "Round": 300, "Revision": 0, "Command": 2, "Lesson": "None", "Game": "LordGame.exe", "Timing": "playing", "TimerReset": 0},
    ).status_code == 200
    assert admin.get(f"/api/v1/devices/{dev_id}/usage?days=1").get_json()["items"][-1]["game_seconds"] == 900

    assert dev_client.post(
        "/sync",
        headers={"Authorization": f"Bearer {token}"},
        json={
            "Today": 15,
            "Round": 15,
            "Revision": 0,
            "Command": 2,
            "Lesson": "None",
            "Game": "LordGame.exe",
            "Timing": "playing",
            "TimerReset": 1,
            "ActiveApp": "LordGame.exe",
            "ActiveTitle": "欢乐斗地主",
            "ActivePath": r"D:\QQGame\LordGame.exe",
            "WatchedGames": [r"D:\QQGame\QQGame.exe"],
            "OpenApps": [
                {"Name": "LordGame.exe", "Title": "欢乐斗地主", "Path": r"D:\QQGame\LordGame.exe"},
                {"Name": "chrome.exe", "Title": "学习网站", "Path": r"C:\Program Files\Google\Chrome\Application\chrome.exe"},
            ],
        },
    ).status_code == 200
    assert admin.get(f"/api/v1/devices/{dev_id}/usage?days=1").get_json()["items"][-1]["game_seconds"] == 15

    # 4. Dashboard exposes live active app, open apps, and remote add_game / remove_game commands
    dash3 = admin.get(f"/api/v1/dashboard?device={dev_id}").get_json()
    assert dash3["status"]["ActiveApp"] == "LordGame.exe"
    assert dash3["status"]["ActiveTitle"] == "欢乐斗地主"
    assert len(dash3["status"]["OpenApps"]) == 2
    assert dash3["status"]["WatchedGames"] == [r"D:\QQGame\QQGame.exe"]

    add_res = admin.post(
        f"/api/v1/devices/{dev_id}/command",
        json={"action": "add_game", "target": r"D:\QQGame\LordGame.exe"},
        headers={"X-CSRF-Token": csrf},
    )
    assert add_res.status_code == 200
    assert add_res.get_json()["command"]["Target"] == r"D:\QQGame\LordGame.exe"

    # Reject self binary as watched game
    bad_res = admin.post(
        f"/api/v1/devices/{dev_id}/command",
        json={"action": "add_game", "target": r"C:\Users\kid\AppData\Local\PinyinBreak\PinyinBreak.exe"},
        headers={"X-CSRF-Token": csrf},
    )
    assert bad_res.status_code == 400

    rem_res = admin.post(
        f"/api/v1/devices/{dev_id}/command",
        json={"action": "remove_game", "target": r"D:\QQGame\QQGame.exe"},
        headers={"X-CSRF-Token": csrf},
    )
    assert rem_res.status_code == 200 and rem_res.get_json()["command"]["Action"] == "remove_game"


