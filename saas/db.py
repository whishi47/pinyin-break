from __future__ import annotations

from contextlib import contextmanager
from datetime import datetime, timezone
import re
import sqlite3
from typing import Any

import pymysql
import pymysql.cursors

from .config import Config


MYSQL_SCHEMA_STATEMENTS = [
    """
    CREATE TABLE IF NOT EXISTS users (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        username VARCHAR(64) NOT NULL UNIQUE,
        password_hash VARCHAR(255) NOT NULL,
        role VARCHAR(16) NOT NULL DEFAULT 'parent',
        plan_tier VARCHAR(16) NOT NULL DEFAULT 'none',
        base_lifetime TINYINT(1) NOT NULL DEFAULT 0,
        plan_expires_at DATETIME NULL,
        addon_bytes BIGINT NOT NULL DEFAULT 0,
        addon_expires_at DATETIME NULL,
        custom_quota_bytes BIGINT NULL,
        disabled TINYINT(1) NOT NULL DEFAULT 0,
        created_at DATETIME NOT NULL
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS license_keys (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        code VARCHAR(32) NOT NULL UNIQUE,
        key_type VARCHAR(32) NOT NULL,
        quota_bytes BIGINT NOT NULL DEFAULT 0,
        duration_days INT NOT NULL DEFAULT 0,
        status VARCHAR(16) NOT NULL DEFAULT 'unused',
        used_by_user_id BIGINT NULL,
        used_at DATETIME NULL,
        note VARCHAR(255) NOT NULL DEFAULT '',
        created_by_user_id BIGINT NULL,
        created_at DATETIME NOT NULL,
        INDEX idx_license_status (status),
        INDEX idx_license_used_by (used_by_user_id)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS devices (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        name VARCHAR(64) NOT NULL,
        token CHAR(43) NOT NULL UNIQUE,
        status_json TEXT NULL,
        policy_json MEDIUMTEXT NULL,
        policy_revision INT NOT NULL DEFAULT 0,
        command_json TEXT NULL,
        command_seq INT NOT NULL DEFAULT 0,
        sync_paused TINYINT(1) NOT NULL DEFAULT 0,
        last_seen_at DATETIME NULL,
        created_at DATETIME NOT NULL,
        INDEX idx_devices_user (user_id)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS pair_codes (
        code CHAR(8) PRIMARY KEY,
        user_id BIGINT NOT NULL,
        device_id BIGINT NULL,
        device_name VARCHAR(64) NOT NULL,
        expires_at DATETIME NOT NULL,
        attempts_left INT NOT NULL DEFAULT 5,
        created_at DATETIME NOT NULL,
        INDEX idx_pair_user (user_id),
        INDEX idx_pair_expires (expires_at)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS storage_blobs (
        sha256 CHAR(64) PRIMARY KEY,
        storage_backend VARCHAR(16) NOT NULL,
        storage_key VARCHAR(255) NOT NULL,
        size_bytes BIGINT NOT NULL,
        ref_count INT NOT NULL DEFAULT 1,
        created_at DATETIME NOT NULL
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS assets (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        sha256 CHAR(64) NOT NULL,
        name VARCHAR(260) NOT NULL,
        kind VARCHAR(16) NOT NULL,
        size_bytes BIGINT NOT NULL,
        created_at DATETIME NOT NULL,
        UNIQUE KEY uq_assets_user_sha (user_id, sha256),
        INDEX idx_assets_user (user_id),
        INDEX idx_assets_sha (sha256)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS audit_logs (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        device_id BIGINT NULL,
        action VARCHAR(48) NOT NULL,
        summary VARCHAR(255) NOT NULL,
        detail_json TEXT NULL,
        created_at DATETIME NOT NULL,
        INDEX idx_audit_user_time (user_id, created_at)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS daily_usage (
        device_id BIGINT NOT NULL,
        stat_date VARCHAR(10) NOT NULL,
        game_seconds INT NOT NULL DEFAULT 0,
        lesson_count INT NOT NULL DEFAULT 0,
        last_lesson VARCHAR(16) NOT NULL DEFAULT 'None',
        updated_at DATETIME NOT NULL,
        PRIMARY KEY (device_id, stat_date)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS plan_presets (
        id BIGINT AUTO_INCREMENT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        name VARCHAR(64) NOT NULL,
        policy_json MEDIUMTEXT NOT NULL,
        created_at DATETIME NOT NULL,
        INDEX idx_presets_user (user_id)
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
    """
    CREATE TABLE IF NOT EXISTS app_settings (
        setting_key VARCHAR(64) PRIMARY KEY,
        setting_value TEXT NOT NULL,
        updated_at DATETIME NOT NULL
    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
    """,
]

SQLITE_SCHEMA_STATEMENTS = [
    """
    CREATE TABLE IF NOT EXISTS users (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        username TEXT NOT NULL UNIQUE,
        password_hash TEXT NOT NULL,
        role TEXT NOT NULL DEFAULT 'parent',
        plan_tier TEXT NOT NULL DEFAULT 'none',
        base_lifetime INTEGER NOT NULL DEFAULT 0,
        plan_expires_at TEXT NULL,
        addon_bytes INTEGER NOT NULL DEFAULT 0,
        addon_expires_at TEXT NULL,
        custom_quota_bytes INTEGER NULL,
        disabled INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS license_keys (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        code TEXT NOT NULL UNIQUE,
        key_type TEXT NOT NULL,
        quota_bytes INTEGER NOT NULL DEFAULT 0,
        duration_days INTEGER NOT NULL DEFAULT 0,
        status TEXT NOT NULL DEFAULT 'unused',
        used_by_user_id INTEGER NULL,
        used_at TEXT NULL,
        note TEXT NOT NULL DEFAULT '',
        created_by_user_id INTEGER NULL,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS devices (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id INTEGER NOT NULL,
        name TEXT NOT NULL,
        token TEXT NOT NULL UNIQUE,
        status_json TEXT NULL,
        policy_json TEXT NULL,
        policy_revision INTEGER NOT NULL DEFAULT 0,
        command_json TEXT NULL,
        command_seq INTEGER NOT NULL DEFAULT 0,
        sync_paused INTEGER NOT NULL DEFAULT 0,
        last_seen_at TEXT NULL,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS pair_codes (
        code TEXT PRIMARY KEY,
        user_id INTEGER NOT NULL,
        device_id INTEGER NULL,
        device_name TEXT NOT NULL,
        expires_at TEXT NOT NULL,
        attempts_left INTEGER NOT NULL DEFAULT 5,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS storage_blobs (
        sha256 TEXT PRIMARY KEY,
        storage_backend TEXT NOT NULL,
        storage_key TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        ref_count INTEGER NOT NULL DEFAULT 1,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS assets (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id INTEGER NOT NULL,
        sha256 TEXT NOT NULL,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        created_at TEXT NOT NULL,
        UNIQUE (user_id, sha256)
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS audit_logs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id INTEGER NOT NULL,
        device_id INTEGER NULL,
        action TEXT NOT NULL,
        summary TEXT NOT NULL,
        detail_json TEXT NULL,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS daily_usage (
        device_id INTEGER NOT NULL,
        stat_date TEXT NOT NULL,
        game_seconds INTEGER NOT NULL DEFAULT 0,
        lesson_count INTEGER NOT NULL DEFAULT 0,
        last_lesson TEXT NOT NULL DEFAULT 'None',
        updated_at TEXT NOT NULL,
        PRIMARY KEY (device_id, stat_date)
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS plan_presets (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id INTEGER NOT NULL,
        name TEXT NOT NULL,
        policy_json TEXT NOT NULL,
        created_at TEXT NOT NULL
    )
    """,
    """
    CREATE TABLE IF NOT EXISTS app_settings (
        setting_key TEXT PRIMARY KEY,
        setting_value TEXT NOT NULL,
        updated_at TEXT NOT NULL
    )
    """,
]


def utcnow() -> datetime:
    return datetime.now(timezone.utc).replace(tzinfo=None, microsecond=0)


def parse_dt(value: Any) -> datetime | None:
    if value is None or value == "":
        return None
    if isinstance(value, datetime):
        return value.replace(tzinfo=None, microsecond=0)
    text = str(value).strip()
    if not text:
        return None
    return datetime.fromisoformat(text.replace("Z", "")).replace(tzinfo=None, microsecond=0)


def format_dt_param(value: Any) -> Any:
    if isinstance(value, datetime):
        return value.replace(tzinfo=None, microsecond=0).strftime("%Y-%m-%d %H:%M:%S")
    return value


class CursorWrapper:
    def __init__(self, cursor: Any, dialect: str):
        self._cursor = cursor
        self._dialect = dialect

    def execute(self, sql: str, params: tuple[Any, ...] | list[Any] = ()) -> "CursorWrapper":
        prepared = tuple(format_dt_param(p) for p in params)
        if self._dialect == "sqlite":
            translated = re.sub(r"\s+FOR\s+UPDATE\b", "", sql, flags=re.IGNORECASE)
            translated = translated.replace("%s", "?")
            self._cursor.execute(translated, prepared)
        else:
            self._cursor.execute(sql, prepared)
        return self

    def fetchone(self) -> dict[str, Any] | None:
        row = self._cursor.fetchone()
        if row is None:
            return None
        return dict(row) if not isinstance(row, dict) else row

    def fetchall(self) -> list[dict[str, Any]]:
        rows = self._cursor.fetchall()
        return [dict(r) if not isinstance(r, dict) else r for r in rows]

    @property
    def lastrowid(self) -> int:
        return int(self._cursor.lastrowid)

    @property
    def rowcount(self) -> int:
        return int(self._cursor.rowcount)


class Database:
    """MySQL-first database layer with an optional SQLite dialect strictly for hermetic unit tests."""

    def __init__(self, config: Config):
        self.config = config
        if config.db_url.startswith("sqlite:///"):
            self.dialect = "sqlite"
            self.sqlite_path = config.db_url[len("sqlite:///") :]
        else:
            self.dialect = "mysql"
            self.sqlite_path = ""

    def _connect(self):
        if self.dialect == "sqlite":
            conn = sqlite3.connect(self.sqlite_path, timeout=15)
            conn.row_factory = sqlite3.Row
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("PRAGMA foreign_keys=ON")
            return conn
        return pymysql.connect(
            host=self.config.mysql_host,
            port=self.config.mysql_port,
            user=self.config.mysql_user,
            password=self.config.mysql_password,
            database=self.config.mysql_database,
            charset="utf8mb4",
            cursorclass=pymysql.cursors.DictCursor,
            autocommit=False,
            connect_timeout=10,
            read_timeout=30,
            write_timeout=30,
        )

    def _ensure_mysql_database(self) -> None:
        if self.dialect != "mysql" or not self.config.mysql_create_db:
            return
        safe_name = self.config.mysql_database
        if not re.fullmatch(r"[A-Za-z0-9_]+", safe_name):
            raise ValueError("Invalid MYSQL_DATABASE name.")
        conn = pymysql.connect(
            host=self.config.mysql_host,
            port=self.config.mysql_port,
            user=self.config.mysql_user,
            password=self.config.mysql_password,
            charset="utf8mb4",
            autocommit=True,
            connect_timeout=10,
        )
        try:
            with conn.cursor() as cur:
                cur.execute(
                    f"CREATE DATABASE IF NOT EXISTS `{safe_name}` "
                    "DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"
                )
        finally:
            conn.close()

    def init_schema(self) -> None:
        self._ensure_mysql_database()
        statements = SQLITE_SCHEMA_STATEMENTS if self.dialect == "sqlite" else MYSQL_SCHEMA_STATEMENTS
        with self.transaction() as cur:
            for stmt in statements:
                cur.execute(stmt)
            # 仅验证成功的地址参与登录，旧用户记录和设备协议保持原样。
            cur.execute("""CREATE TABLE IF NOT EXISTS account_emails (
                user_id BIGINT PRIMARY KEY, email VARCHAR(254) NOT NULL UNIQUE)""")
            cur.execute("""CREATE TABLE IF NOT EXISTS mail_codes (
                code_id CHAR(64) PRIMARY KEY, digest CHAR(64) NOT NULL,
                sent BIGINT NOT NULL, attempts INTEGER NOT NULL)""")
            cur.execute("""CREATE TABLE IF NOT EXISTS smtp_settings (
                id INTEGER PRIMARY KEY, payload TEXT NOT NULL)""")
            # Safe idempotent migration for existing databases created before v2.5
            if self.dialect == "sqlite":
                cols = {r["name"] for r in cur.execute("PRAGMA table_info(devices)").fetchall()}
                if "sync_paused" not in cols:
                    cur.execute("ALTER TABLE devices ADD COLUMN sync_paused INTEGER NOT NULL DEFAULT 0")
            else:
                exists = cur.execute(
                    """
                    SELECT COUNT(*) AS c
                      FROM information_schema.COLUMNS
                     WHERE TABLE_SCHEMA = %s AND TABLE_NAME = 'devices' AND COLUMN_NAME = 'sync_paused'
                    """,
                    (self.config.mysql_database,),
                ).fetchone()
                if not exists or int(exists["c"] or 0) == 0:
                    cur.execute("ALTER TABLE devices ADD COLUMN sync_paused TINYINT(1) NOT NULL DEFAULT 0")

    @contextmanager
    def transaction(self):
        conn = self._connect()
        try:
            if self.dialect == "sqlite":
                conn.execute("BEGIN IMMEDIATE")
            cur = conn.cursor()
            wrapper = CursorWrapper(cur, self.dialect)
            try:
                yield wrapper
                conn.commit()
            except Exception:
                conn.rollback()
                raise
            finally:
                cur.close()
        finally:
            conn.close()

    @contextmanager
    def connection(self):
        conn = self._connect()
        try:
            cur = conn.cursor()
            wrapper = CursorWrapper(cur, self.dialect)
            try:
                yield wrapper
            finally:
                cur.close()
        finally:
            conn.close()
