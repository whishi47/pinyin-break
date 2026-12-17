from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
import os
from pathlib import Path
import secrets

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID


REPO_ROOT = Path(__file__).resolve().parent.parent


def load_env_file(path: Path | None = None) -> None:
    candidates = [path] if path else [
        Path(os.environ["SAAS_ENV_FILE"]) if os.environ.get("SAAS_ENV_FILE") else None,
        REPO_ROOT / "saas" / ".env",
        REPO_ROOT / ".env",
    ]
    for candidate in candidates:
        if not candidate or not candidate.is_file():
            continue
        for raw_line in candidate.read_text(encoding="utf-8").splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, value = line.split("=", 1)
            key = key.strip()
            value = value.strip()
            if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
                value = value[1:-1]
            os.environ.setdefault(key, value)
        break


@dataclass
class Config:
    data_dir: Path
    db_url: str
    mysql_host: str
    mysql_port: int
    mysql_user: str
    mysql_password: str
    mysql_database: str
    mysql_create_db: bool
    secret_key: str
    web_host: str
    web_port: int
    device_host: str
    device_port: int
    public_device_host: str
    cookie_secure: bool
    storage_backend: str
    oss_endpoint: str
    oss_bucket: str
    oss_access_key_id: str
    oss_access_key_secret: str
    oss_prefix: str
    cdn_domain: str
    cdn_auth_key: str
    cdn_sign_ttl: int
    installer_path: Path
    installer_url: str
    admin_username: str
    admin_password: str
    cert_path: Path
    key_path: Path

    @classmethod
    def from_env(cls, env_file: Path | None = None) -> "Config":
        load_env_file(env_file)
        data_dir = Path(os.environ.get("SAAS_DATA_DIR", str(REPO_ROOT / "saas_data"))).resolve()
        data_dir.mkdir(parents=True, exist_ok=True)
        (data_dir / "blobs").mkdir(parents=True, exist_ok=True)
        (data_dir / "tmp").mkdir(parents=True, exist_ok=True)

        secret_key = os.environ.get("SAAS_SECRET_KEY", "").strip()
        if not secret_key:
            secret_file = data_dir / "secret.key"
            if secret_file.is_file():
                secret_key = secret_file.read_text(encoding="utf-8").strip()
            if not secret_key:
                secret_key = secrets.token_urlsafe(48)
                secret_file.write_text(secret_key, encoding="utf-8")

        default_installer = REPO_ROOT / "assets" / "PinyinBreak-Setup.exe"
        installer_path = Path(os.environ.get("INSTALLER_PATH", str(default_installer))).resolve()

        cert_path = Path(os.environ.get("TLS_CERT_PATH", str(data_dir / "server.crt"))).resolve()
        key_path = Path(os.environ.get("TLS_KEY_PATH", str(data_dir / "server.key"))).resolve()

        storage_backend = os.environ.get("STORAGE_BACKEND", "local").strip().lower()
        if storage_backend not in ("local", "oss"):
            raise ValueError(f"Unsupported STORAGE_BACKEND: {storage_backend}")

        return cls(
            data_dir=data_dir,
            db_url=os.environ.get("SAAS_DB_URL", "").strip(),
            mysql_host=os.environ.get("MYSQL_HOST", "127.0.0.1").strip(),
            mysql_port=int(os.environ.get("MYSQL_PORT", "3306")),
            mysql_user=os.environ.get("MYSQL_USER", "root").strip(),
            mysql_password=os.environ.get("MYSQL_PASSWORD", ""),
            mysql_database=os.environ.get("MYSQL_DATABASE", "pinyin_break_saas").strip(),
            mysql_create_db=os.environ.get("MYSQL_CREATE_DB", "1").strip() in ("1", "true", "yes"),
            secret_key=secret_key,
            web_host=os.environ.get("WEB_HOST", "0.0.0.0").strip(),
            web_port=int(os.environ.get("WEB_PORT", "8765")),
            device_host=os.environ.get("DEVICE_HOST", "0.0.0.0").strip(),
            device_port=int(os.environ.get("DEVICE_PORT", "8766")),
            public_device_host=os.environ.get("PUBLIC_ADDRESS", "8.138.196.29").strip(),
            cookie_secure=os.environ.get("COOKIE_SECURE", "0").strip() in ("1", "true", "yes"),
            storage_backend=storage_backend,
            oss_endpoint=os.environ.get("OSS_ENDPOINT", "").strip(),
            oss_bucket=os.environ.get("OSS_BUCKET", "").strip(),
            oss_access_key_id=os.environ.get("OSS_ACCESS_KEY_ID", "").strip(),
            oss_access_key_secret=os.environ.get("OSS_ACCESS_KEY_SECRET", "").strip(),
            oss_prefix=os.environ.get("OSS_PREFIX", "blobs/").strip().lstrip("/"),
            cdn_domain=os.environ.get("CDN_DOMAIN", "").strip().rstrip("/"),
            cdn_auth_key=os.environ.get("CDN_AUTH_KEY", "").strip(),
            cdn_sign_ttl=int(os.environ.get("CDN_SIGN_TTL", "900")),
            installer_path=installer_path,
            installer_url=os.environ.get("INSTALLER_URL", "").strip(),
            admin_username=os.environ.get("ADMIN_USERNAME", "").strip(),
            admin_password=os.environ.get("ADMIN_PASSWORD", "").strip(),
            cert_path=cert_path,
            key_path=key_path,
        )


def ensure_tls_credentials(cert_path: Path, key_path: Path) -> tuple[Path, Path, str]:
    cert_path.parent.mkdir(parents=True, exist_ok=True)
    key_path.parent.mkdir(parents=True, exist_ok=True)
    if not (cert_path.is_file() and key_path.is_file()):
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        label = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "PinyinBreak SaaS")])
        now = datetime.now(timezone.utc)
        certificate = (
            x509.CertificateBuilder()
            .subject_name(label)
            .issuer_name(label)
            .public_key(key.public_key())
            .serial_number(x509.random_serial_number())
            .not_valid_before(now - timedelta(days=1))
            .not_valid_after(now + timedelta(days=3650))
            .sign(key, hashes.SHA256())
        )
        key_path.write_bytes(
            key.private_bytes(
                serialization.Encoding.PEM,
                serialization.PrivateFormat.PKCS8,
                serialization.NoEncryption(),
            )
        )
        cert_path.write_bytes(certificate.public_bytes(serialization.Encoding.PEM))
    certificate = x509.load_pem_x509_certificate(cert_path.read_bytes())
    fingerprint = certificate.fingerprint(hashes.SHA256()).hex()
    return cert_path, key_path, fingerprint
