from __future__ import annotations

import base64
from datetime import timedelta
import hashlib
import io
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


def _extract_csrf(html_text: str) -> str:
    m = re.search(r'name="csrf"\s+value="([^"]+)"', html_text)
    assert m is not None, "CSRF token not found in HTML"
    return m.group(1)


def _login(client, username: str, password: str):
    page = client.get("/login")
    csrf = _extract_csrf(page.get_data(as_text=True))
    res = client.post("/login", data={"csrf": csrf, "username": username, "password": password}, follow_redirects=True)
    assert res.status_code == 200
    return _extract_csrf(res.get_data(as_text=True))


def _register(client, username: str, password: str, license_code: str = ""):
    page = client.get("/register")
    csrf = _extract_csrf(page.get_data(as_text=True))
    res = client.post(
        "/register",
        data={
            "csrf": csrf,
            "username": username,
            "password": password,
            "confirm": password,
            "license_code": license_code,
        },
        follow_redirects=True,
    )
    assert res.status_code == 200
    return _extract_csrf(res.get_data(as_text=True))


def test_full_saas_lifecycle_and_multitenant_isolation(tmp_path: Path):
    config = _make_config(tmp_path, storage_backend="local")
    db, storage, web_app, device_app, _, _, _ = build_apps(config)

    admin_client = web_app.test_client()
    parent_a = web_app.test_client()
    parent_b = web_app.test_client()
    dev_client = device_app.test_client()

    # 1. Admin logs in and generates 2 basic lifetime keys + 1 storage addon key
    admin_csrf = _login(admin_client, "boss", "BossPassword123!")
    res = admin_client.post(
        "/admin/keys/generate",
        data={"csrf": admin_csrf, "preset": "basic_lifetime", "count": "2", "note": "电商测试"},
        follow_redirects=True,
    )
    assert res.status_code == 200
    body = res.get_data(as_text=True)
    basic_codes = re.findall(r"PB-[A-Z0-9]{4}-[A-Z0-9]{4}-[A-Z0-9]{4}", body)
    basic_codes = list(dict.fromkeys(basic_codes))
    assert len(basic_codes) >= 2
    code_a, code_b = basic_codes[0], basic_codes[1]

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
    redeem_res = parent_a.post("/redeem", data={"csrf": csrf_a, "code": code_a}, follow_redirects=True)
    assert "永久激活基础版" in redeem_res.get_data(as_text=True)

    # 4. Parent B tries to reuse code_a -> rejected; uses code_b -> succeeds
    csrf_b = _register(parent_b, "parent_b", "Pass123456")
    reuse_res = parent_b.post("/redeem", data={"csrf": csrf_b, "code": code_a}, follow_redirects=True)
    assert "已被使用" in reuse_res.get_data(as_text=True)
    ok_b = parent_b.post("/redeem", data={"csrf": csrf_b, "code": code_b}, follow_redirects=True)
    assert "永久激活基础版" in ok_b.get_data(as_text=True)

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
        "/admin/keys/generate",
        data={"csrf": admin_csrf, "preset": "pro_yearly", "count": "1", "note": "作废测试"},
        follow_redirects=True,
    )
    code = re.search(r"PB-[A-Z0-9]{4}-[A-Z0-9]{4}-[A-Z0-9]{4}", gen.get_data(as_text=True)).group(0)
    with db.connection() as cur:
        key_id = cur.execute("SELECT id FROM license_keys WHERE code = %s", (code,)).fetchone()["id"]
    rev = admin_client.post(f"/admin/keys/{key_id}/revoke", data={"csrf": admin_csrf}, follow_redirects=True)
    assert "卡密已作废" in rev.get_data(as_text=True)

    # Parent tries to redeem revoked key -> rejected
    p_csrf = _register(parent, "user_rev", "Pass123456")
    bad = parent.post("/redeem", data={"csrf": p_csrf, "code": code}, follow_redirects=True)
    assert "已作废" in bad.get_data(as_text=True)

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

