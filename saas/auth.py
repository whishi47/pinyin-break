from __future__ import annotations

import re
import secrets
from typing import Any

from flask import session
from werkzeug.security import check_password_hash, generate_password_hash

from .db import Database, utcnow


USERNAME_PATTERN = re.compile(r"^[A-Za-z0-9_.\-]{3,32}$")


def hash_password(password: str) -> str:
    return generate_password_hash(password, method="scrypt")


def verify_password(password_hash: str, password: str) -> bool:
    return check_password_hash(password_hash, password)


def ensure_csrf_token() -> str:
    token = session.get("csrf_token")
    if not token:
        token = secrets.token_urlsafe(32)
        session["csrf_token"] = token
    return token


def validate_csrf(submitted: str) -> bool:
    expected = session.get("csrf_token", "")
    return bool(expected) and secrets.compare_digest((submitted or "").encode(), expected.encode())


def register_user(db: Database, username: str, password: str, role: str = "parent", *, verified_email: str = "") -> dict[str, Any]:
    clean_user = (username or "").strip()
    if not USERNAME_PATTERN.fullmatch(clean_user):
        raise ValueError("账号需为 3–32 位字母、数字、下划线或手机号。")
    if not isinstance(password, str) or not 6 <= len(password) <= 128:
        raise ValueError("密码长度需在 6–128 位之间。")
    now = utcnow()
    pwd_hash = hash_password(password)
    with db.transaction() as cur:
        existing = cur.execute("SELECT id FROM users WHERE username = %s", (clean_user,)).fetchone()
        if existing is not None:
            raise ValueError("该账号已被注册，请直接登录或更换账号名。")
        if verified_email and cur.execute(
            "SELECT user_id FROM account_emails WHERE email=%s FOR UPDATE", (verified_email,)
        ).fetchone():
            raise ValueError("该邮箱已绑定，请直接登录。")
        cur.execute(
            """
            INSERT INTO users (username, password_hash, role, plan_tier, base_lifetime, created_at)
            VALUES (%s, %s, %s, 'none', 0, %s)
            """,
            (clean_user, pwd_hash, role, now),
        )
        user_id = cur.lastrowid
        if verified_email:
            cur.execute("INSERT INTO account_emails (user_id, email) VALUES (%s, %s)", (user_id, verified_email))
        return cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()


def authenticate_user(db: Database, username: str, password: str) -> dict[str, Any]:
    clean_user = (username or "").strip()
    with db.connection() as cur:
        if "@" in clean_user:
            user = cur.execute(
                "SELECT u.* FROM users u JOIN account_emails e ON e.user_id=u.id WHERE e.email=%s",
                (clean_user.lower(),),
            ).fetchone()
        else:
            user = cur.execute("SELECT * FROM users WHERE username = %s", (clean_user,)).fetchone()
    if user is None or not verify_password(user["password_hash"], password or ""):
        raise ValueError("账号或密码错误。")
    if user.get("disabled"):
        raise ValueError("该账号已被停用，请联系客服处理。")
    return user


def ensure_admin_account(db: Database, username: str, password: str) -> bool:
    if not username or not password:
        return False
    with db.transaction() as cur:
        existing = cur.execute("SELECT id, role FROM users WHERE username = %s", (username,)).fetchone()
        if existing is not None:
            if existing["role"] != "admin":
                cur.execute("UPDATE users SET role = 'admin', base_lifetime = 1 WHERE id = %s", (existing["id"],))
            return False
        cur.execute(
            """
            INSERT INTO users (username, password_hash, role, plan_tier, base_lifetime, created_at)
            VALUES (%s, %s, 'admin', 'plus', 1, %s)
            """,
            (username, hash_password(password), utcnow()),
        )
        return True


def change_user_password(db: Database, user_id: int, old_password: str, new_password: str) -> str:
    if len(new_password or "") < 6 or len(new_password) > 128:
        raise ValueError("新密码长度需在 6–128 位之间。")
    with db.transaction() as cur:
        user = cur.execute("SELECT id, password_hash FROM users WHERE id = %s FOR UPDATE", (user_id,)).fetchone()
        if user is None:
            raise ValueError("账号不存在。")
        if not verify_password(user["password_hash"], old_password or ""):
            raise ValueError("原密码不正确。")
        updated = hash_password(new_password)
        cur.execute("UPDATE users SET password_hash = %s WHERE id = %s", (updated, user_id))
        return updated


def admin_reset_password(db: Database, target_user_id: int, new_password: str) -> str:
    if len(new_password or "") < 6 or len(new_password) > 128:
        raise ValueError("新密码长度需在 6–128 位之间。")
    with db.transaction() as cur:
        user = cur.execute("SELECT id, username FROM users WHERE id = %s FOR UPDATE", (target_user_id,)).fetchone()
        if user is None:
            raise ValueError("用户不存在。")
        cur.execute("UPDATE users SET password_hash = %s WHERE id = %s", (hash_password(new_password), target_user_id))
        return user["username"]
