from __future__ import annotations

import csv
import hashlib
from pathlib import Path
import secrets
import unicodedata


SUBJECTS = {
    "Pinyin": "中文拼音",
    "Math": "数学",
    "English": "英语",
    "General": "通用问答",
    "WorkBuddy": "AI 启蒙",
}
MODES = {"Typing": "答题练习", "Video": "看视频", "Alternating": "答题和视频交替"}

MAX_CSV_BYTES = 2 * 1024 * 1024
HARD_MAX_VIDEO_BYTES = 512 * 1024 * 1024


def bounded(value, lower: int, upper: int, label: str) -> int:
    try:
        parsed = int(value)
    except (TypeError, ValueError):
        raise ValueError(label) from None
    if not lower <= parsed <= upper:
        raise ValueError(label)
    return parsed


def valid_hash(value: str) -> bool:
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


def normalize_filename(filename: str) -> tuple[str, str]:
    cleaned = (filename or "").replace("\\", "/").strip()
    parts = cleaned.split("/")
    if not cleaned or len(cleaned) > 260 or any(part in ("", ".", "..") for part in parts):
        raise ValueError("文件相对路径无效或超过 260 字。")
    extension = Path(cleaned).suffix.lower()
    if extension not in (".csv", ".mp4"):
        raise ValueError("请选择 CSV 题库或 MP4 视频。")
    kind = "bank" if extension == ".csv" else "video"
    return cleaned, kind


def validate_bank(path: Path) -> bool:
    """Validate CSV study bank. Returns True if generic (题目,答案), False if pinyin (汉字,拼音)."""
    count = 0
    generic = False
    with path.open(encoding="utf-8-sig", newline="") as stream:
        for number, row in enumerate(csv.reader(stream, strict=True), 1):
            row = [column.strip() for column in row]
            if number == 1 and row == ["题目", "答案"]:
                generic = True
                continue
            if generic:
                if (
                    len(row) != 2
                    or not 1 <= len(row[0]) <= 100
                    or not 1 <= len(row[1]) <= 60
                    or any(c in "\r\n\t" for col in row for c in col)
                ):
                    raise ValueError(f"第 {number} 行需要题目、答案，题目最多 100 字，答案最多 60 字。")
                count += 1
                if count > 5000:
                    raise ValueError("题库最多 5000 条。")
                continue
            if not row or (number == 1 and row == ["汉字", "拼音"]):
                continue
            if len(row) != 2 or not 1 <= len(row[0]) <= 6 or not all("一" <= c <= "\u9fff" for c in row[0]):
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
    return generic


def save_stream_to_temp(
    stream,
    filename: str,
    single_file_limit_bytes: int,
    temp_dir: Path,
    expected_sha256: str | None = None,
) -> tuple[Path, str, str, str, int]:
    """Stream upload to temp file, validate limits + CSV format, return (tmp_path, clean_name, kind, sha256, size)."""
    clean_name, kind = normalize_filename(filename)
    if kind == "bank":
        maximum = min(MAX_CSV_BYTES, single_file_limit_bytes) if single_file_limit_bytes > 0 else MAX_CSV_BYTES
    else:
        maximum = min(HARD_MAX_VIDEO_BYTES, single_file_limit_bytes)
    if maximum <= 0:
        raise ValueError("当前账号尚未激活，请先兑换卡密后再上传素材。")

    temp_dir.mkdir(parents=True, exist_ok=True)
    tmp_path = temp_dir / f"upload-{secrets.token_hex(12)}"
    digest = hashlib.sha256()
    size = 0
    try:
        with tmp_path.open("xb") as dest:
            while block := stream.read(1024 * 1024):
                size += len(block)
                if size > maximum:
                    limit_mb = maximum / (1024 * 1024)
                    if kind == "bank":
                        raise ValueError("CSV 题库最大 2 MB。")
                    raise ValueError(f"当前套餐单段 MP4 最大 {limit_mb:.0f} MB，请压缩视频或升级更高套餐。")
                digest.update(block)
                dest.write(block)
        if size == 0:
            raise ValueError("文件是空的。")
        if kind == "bank":
            validate_bank(tmp_path)
        sha256 = digest.hexdigest()
        if expected_sha256 is not None and sha256 != expected_sha256:
            raise ValueError("素材内容摘要不匹配。")
        return tmp_path, clean_name, kind, sha256, size
    except Exception:
        tmp_path.unlink(missing_ok=True)
        raise
