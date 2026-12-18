"""家长账号的发件配置、邮箱验证和密码恢复。"""
import base64
import hashlib
import hmac
import json
import logging
import re
import secrets
import smtplib
import ssl
import time
from concurrent.futures import ThreadPoolExecutor
from email.message import EmailMessage
from threading import BoundedSemaphore

from cryptography.fernet import Fernet, InvalidToken

from .auth import hash_password, verify_password

CODE_TTL = 600
RESEND_INTERVAL = 60
MAX_ATTEMPTS = 5
MAX_SENDS_PER_IP = 20
PURPOSES = {"register": "注册家长账号", "bind": "绑定邮箱", "reset": "重置密码"}
DOMAIN = r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}"
_workers = ThreadPoolExecutor(max_workers=3)
_slots = BoundedSemaphore(24)


def normalize_email(value):
    address = str(value or "").strip().lower()
    if len(address) > 254 or not re.fullmatch(r"[a-z0-9_+%-][a-z0-9_.+%-]{0,63}@" + DOMAIN, address):
        raise ValueError("请输入有效的邮箱地址。")
    if ".." in address or ".@" in address:
        raise ValueError("请输入有效的邮箱地址。")
    return address


def digest(db, *fields):
    return hmac.new(db.config.secret_key.encode(), json.dumps(fields).encode(), "sha256").hexdigest()


def _cipher(db):
    key = hashlib.sha256(b"smtp-v1\0" + db.config.secret_key.encode()).digest()
    return Fernet(base64.urlsafe_b64encode(key))


def _config(db):
    with db.connection() as cur:
        row = cur.execute("SELECT payload FROM smtp_settings WHERE id=1").fetchone()
    if row:
        try:
            return json.loads(_cipher(db).decrypt(row["payload"].encode()))
        except InvalidToken:
            # 变更站点密钥后允许管理员重新录入授权码。
            logging.warning("发件配置解密失败，请重新配置发件邮箱")
    return {}


def enabled(db):
    return bool(_config(db).get("enabled"))


def public_settings(db):
    cfg = _config(db)
    return {key: cfg[key] for key in ("host", "port", "sender", "enabled") if key in cfg}


def configure(db, data):
    old = _config(db)
    host = str(data.get("host", "")).strip().lower()
    sender = normalize_email(data.get("sender"))
    port = data.get("port")
    if len(host) > 253 or not re.fullmatch(DOMAIN, host) or port not in (465, 587):
        raise ValueError("请填写 SMTP 域名并选择 465 或 587 端口。")
    password = data.get("password")
    # 切换服务器或账号必须重新授权，防止旧凭据发送到其他服务器。
    if not password and (host, sender) == (old.get("host"), old.get("sender")):
        password = old.get("password")
    if not isinstance(password, str) or not 1 <= len(password) <= 512:
        raise ValueError("请输入发件邮箱的 SMTP 授权码。")
    cfg = dict(host=host, port=port, sender=sender, password=password, enabled=data.get("enabled") is True)
    payload = _cipher(db).encrypt(json.dumps(cfg).encode()).decode()
    with db.transaction() as cur:
        cur.execute("DELETE FROM smtp_settings WHERE id=1")
        cur.execute("INSERT INTO smtp_settings(id,payload) VALUES(1,%s)", (payload,))


def deliver(cfg, address, subject, body):
    msg = EmailMessage()
    msg["From"] = cfg["sender"]
    msg["To"] = address
    msg["Subject"] = "学习休息站 · " + subject
    msg.set_content(body)
    context = ssl.create_default_context()
    host = cfg["host"]
    try:
        if cfg["port"] == 465:
            client = smtplib.SMTP_SSL(host, 465, timeout=10, context=context)
        else:
            client = smtplib.SMTP(host, 587, timeout=10)
        with client:
            if cfg["port"] == 587:
                client.starttls(context=context)
            client.login(cfg["sender"], cfg["password"])
            client.send_message(msg)
    except (OSError, smtplib.SMTPException, UnicodeError) as exc:
        raise ValueError("邮件发送失败，请检查 SMTP 服务、端口及授权码。") from exc


def test_delivery(db):
    cfg = _config(db)
    if not cfg:
        raise ValueError("请先保存发件配置。")
    deliver(cfg, cfg["sender"], "发件测试", "发件服务连接成功，请在管理后台开启邮箱验证。")


def _send(cfg, email, purpose, code):
    try:
        title = PURPOSES[purpose]
        deliver(cfg, email, title, f"你正在{title}，验证码为 {code}，10 分钟内有效。请勿转发。如非本人操作，请忽略。")
    except ValueError:
        logging.warning("邮箱验证码发送失败，请在后台测试发件配置")
    finally:
        _slots.release()


def _identity(db, purpose, email, actor):
    return digest(db, "code", purpose, email, actor)


def issue(db, data, actor, ip):
    purpose = str(data.get("purpose"))
    if purpose not in PURPOSES or (purpose == "bind" and not actor):
        raise ValueError("验证码用途无效。")
    email = normalize_email(data.get("email"))
    cfg = _config(db)
    if not cfg.get("enabled"):
        raise ValueError("邮箱服务尚未启用，请联系管理员。")
    now = int(time.time())
    key = _identity(db, purpose, email, actor if purpose == "bind" else 0)
    ip_key = digest(db, "ip", ip)
    code = f"{secrets.randbelow(1000000):06d}"
    with db.transaction() as cur:
        cur.execute("DELETE FROM mail_codes WHERE sent<=%s", (now - CODE_TTL,))
        rate = cur.execute("SELECT attempts FROM mail_codes WHERE code_id=%s FOR UPDATE", (ip_key,)).fetchone()
        if rate and rate["attempts"] >= MAX_SENDS_PER_IP:
            raise ValueError("请求过于频繁，请稍后再试。")
        if rate:
            cur.execute("UPDATE mail_codes SET attempts=attempts+1 WHERE code_id=%s", (ip_key,))
        else:
            cur.execute("INSERT INTO mail_codes VALUES (%s,'',%s,1)", (ip_key, now))
        previous = cur.execute("SELECT sent FROM mail_codes WHERE code_id=%s FOR UPDATE", (key,)).fetchone()
        if previous and now - previous["sent"] < RESEND_INTERVAL:
            raise ValueError("请等待 60 秒后重新发送。")
        user = cur.execute(
            "SELECT u.password_hash,u.disabled FROM users u JOIN account_emails e ON u.id=e.user_id WHERE e.email=%s",
            (email,),
        ).fetchone()
        # 未绑定邮箱也写入相同的冷却记录，避免通过响应判断账号是否存在。
        allowed = bool(user and not user["disabled"]) if purpose == "reset" else not user
        stamp = user["password_hash"] if user and purpose == "reset" else ""
        cur.execute("DELETE FROM mail_codes WHERE code_id=%s", (key,))
        cur.execute("INSERT INTO mail_codes VALUES(%s,%s,%s,0)",
                    (key, digest(db, key, code, stamp) if allowed else "", now))
    if allowed:
        if not _slots.acquire(blocking=False):
            raise ValueError("邮件任务繁忙，请稍后再试。")
        _workers.submit(_send, cfg, email, purpose, code)


def consume(db, data, purpose, actor=0):
    """失败计数和一次性核销均在锁内提交，重置时同时校验原密码版本。"""
    email = normalize_email(data.get("email"))
    key = _identity(db, purpose, email, actor)
    code = str(data.get("code", "")).strip()
    if not enabled(db) or not re.fullmatch(r"[0-9]{6}", code):
        raise ValueError("请填写六位邮箱验证码并确认邮箱服务已开启。")
    if purpose in ("register", "reset"):
        password = data.get("password")
        if not isinstance(password, str) or not 6 <= len(password) <= 128:
            raise ValueError("密码长度需在 6–128 位之间。")
        if password != data.get("confirm", password):
            raise ValueError("两次输入的密码不一致。")
    valid = False
    with db.transaction() as cur:
        row = cur.execute("SELECT * FROM mail_codes WHERE code_id=%s FOR UPDATE", (key,)).fetchone()
        if row and time.time() - row["sent"] < CODE_TTL and row["attempts"] < MAX_ATTEMPTS:
            stamp = ""
            if purpose == "reset":
                user = cur.execute(
                    """SELECT u.id,u.password_hash FROM users u JOIN account_emails e ON u.id=e.user_id
                       WHERE e.email=%s AND u.disabled=0 FOR UPDATE""", (email,),
                ).fetchone()
                stamp = user["password_hash"] if user else ""
            valid = secrets.compare_digest(row["digest"], digest(db, key, code, stamp))
            if not valid:
                cur.execute("UPDATE mail_codes SET attempts=attempts+1 WHERE code_id=%s", (key,))
            else:
                cur.execute("DELETE FROM mail_codes WHERE code_id=%s", (key,))
                if purpose == "reset":
                    cur.execute("UPDATE users SET password_hash=%s WHERE id=%s", (hash_password(password), user["id"]))
                elif purpose == "bind":
                    user = cur.execute("SELECT password_hash FROM users WHERE id=%s FOR UPDATE", (actor,)).fetchone()
                    password = data.get("password")
                    if not isinstance(password, str) or not verify_password(user["password_hash"], password):
                        raise ValueError("当前密码不正确。")
                    existing = cur.execute("SELECT user_id FROM account_emails WHERE user_id=%s OR email=%s",
                                           (actor, email)).fetchone()
                    if existing:
                        raise ValueError("账号或邮箱已经绑定。")
                    cur.execute("INSERT INTO account_emails VALUES(%s,%s)", (actor, email))
    if not valid:
        raise ValueError("验证码无效或已过期，请检查邮箱和验证码。")
    return email
