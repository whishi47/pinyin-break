import argparse
import csv
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import threading

from cheroot.ssl.builtin import BuiltinSSLAdapter
from cheroot.wsgi import Server
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID
from flask import Flask, abort, jsonify, render_template, request, send_file


FILE_LIMIT = 512 * 1024 * 1024
TEMPLATE_ROOT = Path(__file__).parent
MODES = {"Typing": "拼音打字", "Video": "看视频", "Alternating": "打字和视频交替"}


def credentials(root):
    cert_path, key_path = root / "server.crt", root / "server.key"
    if not (cert_path.exists() and key_path.exists()):
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        label = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "PinyinBreak Local")])
        now = datetime.now(timezone.utc)
        certificate = (
            x509.CertificateBuilder().subject_name(label).issuer_name(label).public_key(key.public_key())
            .serial_number(x509.random_serial_number()).not_valid_before(now - timedelta(days=1))
            .not_valid_after(now + timedelta(days=3650)).sign(key, hashes.SHA256())
        )
        key_path.write_bytes(key.private_bytes(
            serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        cert_path.write_bytes(certificate.public_bytes(serialization.Encoding.PEM))
    certificate = x509.load_pem_x509_certificate(cert_path.read_bytes())
    return cert_path, key_path, certificate.fingerprint(hashes.SHA256()).hex()


def local_ip():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        try:
            probe.connect(("192.0.2.1", 80))
            return probe.getsockname()[0]
        except OSError:
            return "127.0.0.1"


@contextmanager
def database(root):
    connection = sqlite3.connect(root / "state.sqlite3", timeout=10)
    connection.row_factory = sqlite3.Row
    try:
        with connection:
            yield connection
    finally:
        connection.close()


def initialize(root):
    root.mkdir(parents=True, exist_ok=True)
    (root / "files").mkdir(exist_ok=True)
    with database(root) as db:
        db.executescript("""
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY, value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS assets (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, size INTEGER NOT NULL
            );
        """)
        db.execute("INSERT OR IGNORE INTO settings VALUES ('token', ?)", (secrets.token_urlsafe(32),))


def read(db, key, fallback=None):
    row = db.execute("SELECT value FROM settings WHERE key = ?", (key,)).fetchone()
    return fallback if row is None else row[0]


def write(db, key, value):
    db.execute("INSERT INTO settings VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
               (key, value))


def bounded(value, lower, upper, label):
    try:
        parsed = int(value)
    except (TypeError, ValueError):
        raise ValueError(label) from None
    if not lower <= parsed <= upper:
        raise ValueError(label)
    return parsed


def valid_hash(value):
    return len(value) == 64 and all(character in "0123456789abcdef" for character in value)


def create_apps(root, address, admin_port, device_port, fingerprint):
    parent = Flask("parent", template_folder=str(TEMPLATE_ROOT),
                   static_folder=str(TEMPLATE_ROOT / "assets"), static_url_path="/assets")
    device = Flask("device")
    parent.config.update(MAX_CONTENT_LENGTH=FILE_LIMIT + 1024 * 1024,
                         TRUSTED_HOSTS=["127.0.0.1", "localhost"])
    device.config["MAX_CONTENT_LENGTH"] = 4096
    csrf = secrets.token_urlsafe(32)

    @parent.before_request
    def check_local():
        if request.remote_addr != "127.0.0.1":
            abort(403)
        if request.method == "POST" and not secrets.compare_digest(request.form.get("csrf", "").encode(), csrf.encode()):
            abort(403)

    @parent.after_request
    def dashboard_headers(response):
        response.headers["Cache-Control"] = "no-store"
        response.headers["Content-Security-Policy"] = (
            "default-src 'none'; style-src 'self'; font-src 'self'; script-src 'self'; connect-src 'self'; "
            "img-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
        )
        response.headers["Referrer-Policy"] = "no-referrer"
        return response

    def snapshot(db):
        policy = json.loads(read(db, "policy", "{}"))
        command = json.loads(read(db, "command", "{}"))
        status = json.loads(read(db, "status", "{}"))
        now = datetime.now().timestamp()
        online = bool(status) and now - status["seen"] < 35
        latest = ""
        if status:
            china = timezone(timedelta(hours=8))
            last_seen = datetime.fromtimestamp(status["seen"], china)
            latest = last_seen.strftime("%m-%d %H:%M:%S")
            if last_seen.date() != datetime.now(china).date():
                status.pop("Today", None)
        if not command:
            receipt = ""
        elif status.get("Command", 0) >= command["Id"]:
            receipt = "上一条操作已收到"
        elif command["Expires"] <= now:
            receipt = "上次操作已过期，请重新发送。"
        else:
            receipt = "等待孩子端接收，操作两分钟内有效。"
        sync = "未发布" if not policy else "已同步" if status.get("Revision") == policy["Revision"] else "待同步"
        return dict(status=status, latest=latest, online=online, receipt=receipt, sync=sync, policy=policy)

    def render(message="", error=False):
        with database(root) as db:
            assets = db.execute("SELECT * FROM assets ORDER BY rowid").fetchall()
            state = snapshot(db)
            token = read(db, "token")
        pairing = f"https://{address}:{device_port}|{fingerprint}|{token}"
        return render_template("parent.html", assets=assets, modes=MODES, pairing=pairing, csrf=csrf,
                               message=message, error=error, **state)

    @parent.get("/")
    def dashboard():
        return render()

    @parent.get("/status")
    def device_status():
        with database(root) as db:
            state = snapshot(db)
        return jsonify(state)

    @parent.post("/pair-code")
    def issue_code():
        digits = f"{secrets.randbelow(100000000):08d}"
        expiry = datetime.now().timestamp() + 600
        with database(root) as db:
            write(db, "enrollment", json.dumps(dict(code=digits, expires=expiry, attempts=5)))
        return jsonify(code=digits, seconds=600)

    @parent.post("/upload")
    def upload():
        uploaded = request.files.get("file")
        if uploaded is None or not uploaded.filename:
            return render("请选择题库或视频文件。", True), 400
        filename = Path(uploaded.filename.replace("\\", "/")).name
        extension = Path(filename).suffix.lower()
        if extension not in (".csv", ".mp4"):
            return render("请选择 CSV 题库或 MP4 视频。", True), 400
        kind, maximum = ("bank", 2 * 1024 * 1024) if extension == ".csv" else ("video", FILE_LIMIT)
        temporary = root / "files" / ("upload-" + secrets.token_hex(12))
        digest = hashlib.sha256()
        size = 0
        try:
            with temporary.open("xb") as destination:
                while block := uploaded.stream.read(1024 * 1024):
                    size += len(block)
                    if size > maximum:
                        raise ValueError("CSV 最大 2 MB，单段 MP4 最大 512 MB。")
                    digest.update(block)
                    destination.write(block)
            if size == 0:
                raise ValueError("文件是空的。")
            if kind == "bank":
                validate_bank(temporary)
            identity = digest.hexdigest()
            os.replace(temporary, root / "files" / identity)
            with database(root) as db:
                db.execute("INSERT OR IGNORE INTO assets VALUES (?, ?, ?, ?)", (identity, filename, kind, size))
        except (ValueError, UnicodeError, csv.Error) as error:
            return render(str(error), True), 400
        finally:
            temporary.unlink(missing_ok=True)
        return render("文件已上传。发布学习设置后，孩子端才会使用这些文件。")

    @parent.post("/publish")
    def publish():
        try:
            minutes = bounded(request.form.get("minutes"), 1, 240, "游戏时间需为 1–240 分钟。")
            practice = bounded(request.form.get("practice"), 6, 96, "练习字数需为 6–96。")
            mode = request.form.get("mode")
            if mode not in MODES:
                raise ValueError("请选择学习任务。")
            bank = request.form.get("bank", "")
            videos = list(dict.fromkeys(request.form.getlist("video")))
            if len(videos) > 20 or (mode != "Typing" and not videos):
                raise ValueError("请为视频模式选择 1–20 段已上传的视频。")
            with database(root) as db:
                db.execute("BEGIN IMMEDIATE")
                assets = {row["id"]: row["kind"] for row in db.execute("SELECT id, kind FROM assets")}
                if (bank and assets.get(bank) != "bank") or any(assets.get(video) != "video" for video in videos):
                    raise ValueError("选中的素材已不可用。")
                previous = json.loads(read(db, "policy", "{}"))
                policy = dict(Revision=previous.get("Revision", 0) + 1, Minutes=minutes,
                              PracticeLength=practice, Mode=mode, Bank=bank, Videos=videos)
                write(db, "policy", json.dumps(policy))
        except ValueError as error:
            return render(str(error), True), 400
        return render("已发布。孩子端联网后自动同步，正在进行的任务结束后启用新设置。")

    @parent.post("/command")
    def command():
        action = request.form.get("action")
        if action not in ("start", "release"):
            abort(400)
        with database(root) as db:
            db.execute("BEGIN IMMEDIATE")
            previous = json.loads(read(db, "command", "{}"))
            write(db, "command", json.dumps(dict(Id=previous.get("Id", 0) + 1, Action=action,
                                                Expires=datetime.now().timestamp() + 120)))
        return render("操作已发送。两分钟内未送达会自动过期。")

    @parent.post("/renew")
    def renew():
        with database(root) as db:
            write(db, "token", secrets.token_urlsafe(32))
            db.execute("DELETE FROM settings WHERE key IN ('status', 'command', 'enrollment')")
        return render("已更换配对码，原先的配对已失效。")

    @device.before_request
    def check_token():
        if request.endpoint == "enroll":
            return
        with database(root) as db:
            token = read(db, "token")
        expected = "Bearer " + token
        if not secrets.compare_digest(request.headers.get("Authorization", "").encode(), expected.encode()):
            abort(401)

    @device.post("/pair")
    def enroll():
        digits = request.get_data()
        if len(digits) != 8 or not digits.isdigit():
            abort(403)
        with database(root) as db:
            db.execute("BEGIN IMMEDIATE")
            invitation = json.loads(read(db, "enrollment", "null"))
            if not invitation or invitation["expires"] <= datetime.now().timestamp():
                abort(403)
            matched = secrets.compare_digest(digits, invitation["code"].encode())
            invitation["attempts"] -= 1
            if matched or invitation["attempts"] == 0:
                db.execute("DELETE FROM settings WHERE key = 'enrollment'")
            else:
                write(db, "enrollment", json.dumps(invitation))
            if matched:
                return read(db, "token"), 200, {"Cache-Control": "no-store", "Content-Type": "text/plain"}
        # 在事务提交后返回失败，保证每次错误输入都消耗一次机会。
        abort(403)

    @device.post("/sync")
    def sync():
        payload = request.get_json()
        if not isinstance(payload, dict):
            abort(400)
        status = {"seen": datetime.now().timestamp()}
        try:
            for key in ("Today", "Round", "Revision", "Command"):
                status[key] = bounded(payload.get(key), 0, 2147483647, "设备状态格式有误")
        except ValueError:
            abort(400)
        lesson = payload.get("Lesson")
        status["Lesson"] = lesson if lesson in ("Typing", "Video") else "None"
        game = payload.get("Game")
        if isinstance(game, str) and game.lower().endswith(".exe") and len(game) <= 260:
            status["Game"] = game.replace("\\", "/").split("/")[-1]
        timing = payload.get("Timing")
        if timing in ("playing", "idle", "disabled"):
            status["Timing"] = timing
        with database(root) as db:
            write(db, "status", json.dumps(status))
            policy = json.loads(read(db, "policy", "null"))
            command = json.loads(read(db, "command", "null"))
        if command and (command["Id"] <= status["Command"] or command["Expires"] <= status["seen"]):
            command = None
        return jsonify(Policy=policy, Command=command)

    @device.get("/files/<identity>")
    def download(identity):
        if not valid_hash(identity):
            abort(404)
        with database(root) as db:
            policy = json.loads(read(db, "policy", "{}"))
            allowed = policy.get("Videos", []) + [policy.get("Bank")]
            if identity not in allowed:
                abort(404)
            asset = db.execute("SELECT kind FROM assets WHERE id = ?", (identity,)).fetchone()
        if asset is None or not (root / "files" / identity).is_file():
            abort(404)
        mime = "video/mp4" if asset["kind"] == "video" else "text/csv; charset=utf-8"
        return send_file(root / "files" / identity, mimetype=mime, conditional=True)

    return parent, device


def validate_bank(path):
    import unicodedata

    count = 0
    with path.open(encoding="utf-8-sig", newline="") as stream:
        for number, row in enumerate(csv.reader(stream, strict=True), 1):
            row = [column.strip() for column in row]
            if not row or (number == 1 and row == ["汉字", "拼音"]):
                continue
            if len(row) != 2 or not 1 <= len(row[0]) <= 6 or not all("一" <= c <= "鿿" for c in row[0]):
                raise ValueError(f"题库第 {number} 行需填写 1–6 个汉字和对应拼音。")
            syllables = row[1].lower().split()
            for syllable in syllables:
                letters = unicodedata.normalize("NFD", syllable)
                if not 1 <= sum("a" <= c <= "z" for c in letters) <= 6 or any(
                    not ("a" <= c <= "z" or c in "\u0300\u0301\u0304\u0308\u030c") for c in letters
                ):
                    raise ValueError(f"题库第 {number} 行的拼音格式有误。")
            if len(syllables) != len(row[0]):
                raise ValueError(f"题库第 {number} 行的拼音数量和汉字数量不一致。")
            count += 1
            if count > 5000:
                raise ValueError("题库最多 5000 条。")
    if not count:
        raise ValueError("题库为空。")


def main():
    parser = argparse.ArgumentParser(description="拼音休息站家长后台")
    parser.add_argument("--data", type=Path, default=Path(os.environ.get("LOCALAPPDATA", ".")) / "PinyinBreakParent")
    parser.add_argument("--address", default=local_ip())
    parser.add_argument("--listen")
    parser.add_argument("--admin-port", type=int, default=8765)
    parser.add_argument("--device-port", type=int, default=8766)
    arguments = parser.parse_args()
    address = ipaddress.IPv4Address(arguments.address)
    listen = ipaddress.IPv4Address(arguments.listen or str(address))
    if address.is_unspecified or address.is_multicast or (address.is_global and not arguments.listen):
        parser.error("云端部署需同时指定公网地址和服务监听地址。")
    root = arguments.data.resolve()
    initialize(root)
    cert_path, key_path, fingerprint = credentials(root)
    admin_app, device_app = create_apps(root, str(address), arguments.admin_port, arguments.device_port, fingerprint)
    admin = Server(("127.0.0.1", arguments.admin_port), admin_app, numthreads=4)
    peer = Server((str(listen), arguments.device_port), device_app, numthreads=4)
    peer.ssl_adapter = BuiltinSSLAdapter(str(cert_path), str(key_path))
    admin.max_request_body_size = FILE_LIMIT + 1024 * 1024
    peer.max_request_body_size = 4096
    peer.prepare()
    try:
        admin.prepare()
        thread = threading.Thread(target=peer.serve, daemon=True)
        thread.start()
        print(f"Parent dashboard: http://127.0.0.1:{arguments.admin_port}", flush=True)
        print(f"Device endpoint: https://{address}:{arguments.device_port}", flush=True)
        print("Keep this window open. Press Ctrl+C to stop.", flush=True)
        try:
            admin.serve()
        finally:
            admin.stop()
    except KeyboardInterrupt:
        pass
    finally:
        peer.stop()


if __name__ == "__main__":
    main()
