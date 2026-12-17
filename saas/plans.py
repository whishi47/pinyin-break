from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timedelta
import secrets
from typing import Any

from .db import Database, parse_dt, utcnow


MB = 1024 * 1024
GB = 1024 * 1024 * 1024

TIER_SPECS: dict[str, dict[str, Any]] = {
    "none": {
        "label": "未激活",
        "quota_bytes": 0,
        "single_file_limit_bytes": 0,
        "max_devices": 0,
    },
    "basic": {
        "label": "基础版（永久买断）",
        "quota_bytes": 500 * MB,
        "single_file_limit_bytes": 100 * MB,
        "max_devices": 1,
    },
    "pro": {
        "label": "进阶版（含基础永久）",
        "quota_bytes": 2 * GB,
        "single_file_limit_bytes": 300 * MB,
        "max_devices": 2,
    },
    "plus": {
        "label": "Plus 版（含基础永久）",
        "quota_bytes": 10 * GB,
        "single_file_limit_bytes": 512 * MB,
        "max_devices": 3,
    },
}

KEY_TYPE_LABELS: dict[str, str] = {
    "basic_lifetime": "基础版买断卡（500MB · 永久）",
    "pro_yearly": "进阶版年卡（含基础永久 + 2GB / 年）",
    "plus_yearly": "Plus 版年卡（含基础永久 + 10GB / 年）",
    "storage_addon": "空间扩容卡（含基础激活 + 额外空间）",
}

KEY_PRESETS: dict[str, dict[str, Any]] = {
    "basic_lifetime": {
        "key_type": "basic_lifetime",
        "label": "基础版买断卡（500MB · 单文件100MB · 1台 · 永久）",
        "quota_bytes": 500 * MB,
        "duration_days": 0,
    },
    "pro_yearly": {
        "key_type": "pro_yearly",
        "label": "进阶版年卡（含基础永久 · 2GB · 单文件300MB · 2台 · 365天）",
        "quota_bytes": 2 * GB,
        "duration_days": 365,
    },
    "plus_yearly": {
        "key_type": "plus_yearly",
        "label": "Plus 版年卡（含基础永久 · 10GB · 单文件512MB · 3台 · 365天）",
        "quota_bytes": 10 * GB,
        "duration_days": 365,
    },
    "addon_2g_yearly": {
        "key_type": "storage_addon",
        "label": "扩容卡 +2GB（含基础激活 · 单文件300MB · 365天）",
        "quota_bytes": 2 * GB,
        "duration_days": 365,
    },
    "addon_5g_yearly": {
        "key_type": "storage_addon",
        "label": "扩容卡 +5GB（含基础激活 · 单文件512MB · 365天）",
        "quota_bytes": 5 * GB,
        "duration_days": 365,
    },
}

CODE_ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"


def format_bytes(size: int) -> str:
    if size <= 0:
        return "0 MB"
    if size >= GB:
        return f"{size / GB:.2f} GB"
    if size >= MB:
        return f"{size / MB:.1f} MB"
    return f"{max(1, size // 1024)} KB"


@dataclass
class Entitlement:
    active: bool
    tier: str
    tier_label: str
    quota_bytes: int
    single_file_limit_bytes: int
    max_devices: int
    base_lifetime: bool
    plan_expires_at: datetime | None
    addon_bytes: int
    addon_expires_at: datetime | None
    expired_downgraded: bool

    def to_dict(self) -> dict[str, Any]:
        return {
            "active": self.active,
            "tier": self.tier,
            "tier_label": self.tier_label,
            "quota_bytes": self.quota_bytes,
            "quota_text": format_bytes(self.quota_bytes),
            "single_file_limit_bytes": self.single_file_limit_bytes,
            "single_file_limit_text": format_bytes(self.single_file_limit_bytes),
            "max_devices": self.max_devices,
            "base_lifetime": self.base_lifetime,
            "plan_expires_at": self.plan_expires_at.strftime("%Y-%m-%d") if self.plan_expires_at else None,
            "addon_bytes": self.addon_bytes,
            "addon_text": format_bytes(self.addon_bytes) if self.addon_bytes > 0 else "",
            "addon_expires_at": self.addon_expires_at.strftime("%Y-%m-%d") if self.addon_expires_at else None,
            "expired_downgraded": self.expired_downgraded,
        }


def effective_entitlement(user: dict[str, Any], now: datetime | None = None) -> Entitlement:
    now = now or utcnow()
    role = user.get("role") or "parent"
    stored_tier = user.get("plan_tier") or "none"
    base_lifetime = bool(user.get("base_lifetime"))
    plan_expires = parse_dt(user.get("plan_expires_at"))
    addon_bytes = int(user.get("addon_bytes") or 0)
    addon_expires = parse_dt(user.get("addon_expires_at"))
    custom_quota = user.get("custom_quota_bytes")

    expired_downgraded = False
    if role == "admin" and stored_tier in ("pro", "plus") and plan_expires is None:
        # 管理员账号默认享有永久高阶权益
        tier = stored_tier
    elif stored_tier in ("pro", "plus") and (plan_expires is None or plan_expires > now):
        tier = stored_tier
    elif base_lifetime or stored_tier == "basic":
        tier = "basic"
        if stored_tier in ("pro", "plus") and plan_expires and plan_expires <= now:
            expired_downgraded = True
    else:
        tier = "none"

    spec = TIER_SPECS[tier]
    active = tier != "none"
    quota = int(spec["quota_bytes"])
    single_limit = int(spec["single_file_limit_bytes"])
    max_devices = int(spec["max_devices"])

    active_addon = 0
    if active and addon_bytes > 0 and (addon_expires is None or addon_expires > now):
        active_addon = addon_bytes
        quota += active_addon
    elif addon_bytes > 0 and addon_expires is not None and addon_expires <= now:
        expired_downgraded = True

    if custom_quota is not None:
        custom_val = int(custom_quota)
        quota = max(0, custom_val)
        if custom_val > 0 and not active:
            active = True
            tier = "basic"
            max_devices = max(1, max_devices)

    # 高空间用户（含扩容卡或自定义大空间）自动放宽单文件上限，避免有 5GB 空间却传不了 >100MB 视频
    if active:
        if quota >= 5 * GB:
            single_limit = max(single_limit, 512 * MB)
        elif quota >= 2 * GB:
            single_limit = max(single_limit, 300 * MB)

    tier_label = TIER_SPECS[tier]["label"]
    if tier in ("pro", "plus") and plan_expires is None:
        tier_label = "Plus 版（永久）" if tier == "plus" else "进阶版（永久）"

    return Entitlement(
        active=active,
        tier=tier,
        tier_label=tier_label,
        quota_bytes=quota,
        single_file_limit_bytes=single_limit,
        max_devices=max_devices,
        base_lifetime=base_lifetime,
        plan_expires_at=plan_expires if tier in ("pro", "plus") else None,
        addon_bytes=active_addon,
        addon_expires_at=addon_expires if active_addon > 0 else None,
        expired_downgraded=expired_downgraded,
    )


def _new_code() -> str:
    groups = ["".join(secrets.choice(CODE_ALPHABET) for _ in range(4)) for _ in range(3)]
    return "PB-" + "-".join(groups)


def normalize_code(raw: str) -> str:
    cleaned = "".join(ch for ch in (raw or "").upper().strip() if ch.isalnum() or ch == "-")
    if len(cleaned) == 14 and cleaned.startswith("PB") and "-" not in cleaned:
        return f"PB-{cleaned[2:6]}-{cleaned[6:10]}-{cleaned[10:14]}"
    return cleaned


def generate_license_keys(
    db: Database,
    preset_id: str,
    count: int,
    note: str = "",
    created_by_user_id: int | None = None,
) -> list[str]:
    if preset_id not in KEY_PRESETS:
        raise ValueError("无效的卡密套餐类型。")
    if not 1 <= count <= 100:
        raise ValueError("单次批量生成数量需在 1–100 之间。")
    preset = KEY_PRESETS[preset_id]
    note_clean = (note or "").strip()[:200]
    now = utcnow()
    codes: list[str] = []
    with db.transaction() as cur:
        for _ in range(count):
            for _attempt in range(20):
                code = _new_code()
                existing = cur.execute("SELECT id FROM license_keys WHERE code = %s", (code,)).fetchone()
                if existing is None:
                    cur.execute(
                        """
                        INSERT INTO license_keys
                            (code, key_type, quota_bytes, duration_days, status, note, created_by_user_id, created_at)
                        VALUES (%s, %s, %s, %s, 'unused', %s, %s, %s)
                        """,
                        (
                            code,
                            preset["key_type"],
                            preset["quota_bytes"],
                            preset["duration_days"],
                            note_clean,
                            created_by_user_id,
                            now,
                        ),
                    )
                    codes.append(code)
                    break
            else:
                raise RuntimeError("生成唯一卡密失败，请重试。")
    return codes


def redeem_license_key(db: Database, user_id: int, raw_code: str, now: datetime | None = None) -> tuple[str, Entitlement]:
    """Redeem any license key. All higher-tier and storage keys automatically include base lifetime activation."""
    code = normalize_code(raw_code)
    if not code or len(code) < 8:
        raise ValueError("请输入正确的卡密格式（例如 PB-XXXX-XXXX-XXXX）。")
    now = now or utcnow()
    with db.transaction() as cur:
        key = cur.execute("SELECT * FROM license_keys WHERE code = %s FOR UPDATE", (code,)).fetchone()
        if key is None:
            raise ValueError("卡密不存在，请检查是否输入有误。")
        if key["status"] == "used":
            raise ValueError("该卡密已被使用。")
        if key["status"] == "revoked":
            raise ValueError("该卡密已作废。")

        user = cur.execute("SELECT * FROM users WHERE id = %s FOR UPDATE", (user_id,)).fetchone()
        if user is None:
            raise ValueError("用户不存在。")

        key_type = key["key_type"]
        duration_days = int(key["duration_days"] or 0)
        quota_bytes = int(key["quota_bytes"] or 0)

        plan_tier = user["plan_tier"]
        base_lifetime = int(user["base_lifetime"] or 0)
        plan_expires = parse_dt(user["plan_expires_at"])
        addon_bytes = int(user["addon_bytes"] or 0)
        addon_expires = parse_dt(user["addon_expires_at"])

        if key_type == "basic_lifetime":
            base_lifetime = 1
            if plan_tier == "none":
                plan_tier = "basic"
            message = "兑换成功！已永久激活基础版（500 MB 云存储 · 单文件 100 MB）。"
        elif key_type in ("pro_yearly", "plus_yearly"):
            target_tier = "pro" if key_type == "pro_yearly" else "plus"
            # 购买进阶版或 Plus 版自动包含基础版永久买断，无需先兑基础卡
            base_lifetime = 1
            rank = {"none": 0, "basic": 1, "pro": 2, "plus": 3}
            active_high = plan_tier in ("pro", "plus") and (plan_expires is None or plan_expires > now)
            if active_high and rank[plan_tier] > rank[target_tier]:
                raise ValueError("当前已是更高级的 Plus 版且在有效期内，无需兑换进阶版。")
            if active_high and plan_expires is None and plan_tier == target_tier:
                message = f"当前账号已是永久 {TIER_SPECS[target_tier]['label']}。"
            else:
                base_start = plan_expires if (active_high and plan_expires and plan_tier == target_tier) else now
                plan_tier = target_tier
                plan_expires = base_start + timedelta(days=duration_days or 365)
                label = TIER_SPECS[target_tier]["label"]
                message = f"兑换成功！已开通{label}，有效期至 {plan_expires.strftime('%Y-%m-%d')}（到期后自动保底基础买断版）。"
        elif key_type == "storage_addon":
            # 扩容卡同样自动包含基础买断激活，新用户直接兑换一步到位
            base_lifetime = 1
            if plan_tier == "none":
                plan_tier = "basic"
            if addon_expires and addon_expires <= now:
                addon_bytes = 0
                addon_expires = None
            addon_bytes += quota_bytes
            if duration_days > 0:
                base_start = addon_expires if (addon_expires and addon_expires > now) else now
                addon_expires = base_start + timedelta(days=duration_days)
            message = f"兑换成功！已激活账号并叠加 {format_bytes(quota_bytes)} 云存储空间。"
        else:
            raise ValueError("不支持的卡密类型。")

        cur.execute(
            """
            UPDATE users
               SET plan_tier = %s,
                   base_lifetime = %s,
                   plan_expires_at = %s,
                   addon_bytes = %s,
                   addon_expires_at = %s
             WHERE id = %s
            """,
            (plan_tier, base_lifetime, plan_expires, addon_bytes, addon_expires, user_id),
        )
        cur.execute(
            """
            UPDATE license_keys
               SET status = 'used',
                   used_by_user_id = %s,
                   used_at = %s
             WHERE id = %s
            """,
            (user_id, now, key["id"]),
        )
        updated_user = cur.execute("SELECT * FROM users WHERE id = %s", (user_id,)).fetchone()
        return message, effective_entitlement(updated_user, now)
