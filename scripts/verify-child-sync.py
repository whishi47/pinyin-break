"""使用临时目录与本机 HTTPS 家长服务验证共享 Rust 设备协议。"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def main():
    root = Path(__file__).resolve().parents[1]
    build = subprocess.run(
        ["cargo", "test", "--locked", "--no-run", "--message-format=json"],
        cwd=root, stdout=subprocess.PIPE, check=True, encoding="utf-8",
    )
    # 从本次编译结果定位测试程序，避免误用历史构建或安装目录中的程序。
    client, = (
        message["executable"] for message in map(json.loads, build.stdout.splitlines())
        if message["reason"] == "compiler-artifact" and message["profile"]["test"]
        and message["target"]["name"] == "PinyinBreak" and message["executable"]
    )
    with tempfile.TemporaryDirectory(prefix="pinyin-sync-") as directory:
        base = Path(directory)
        # 原验证器按工作目录的相对路径读取五行拼音模板与测试媒体。
        work = base / "run" / "client"
        (work / "src").mkdir(parents=True)
        (base / "outputs").mkdir()
        rows = (root / "src/builtin.csv").read_text(encoding="utf-8-sig").splitlines()[:5]
        (base / "outputs/拼音题库模板.csv").write_text(
            "汉字,拼音\n" + "\n".join(rows) + "\n", encoding="utf-8"
        )
        for asset in ("fixture-lesson.mp4", "src/math.csv", "src/general.csv", "src/english.csv"):
            shutil.copyfile(root / asset, work / asset)
        subprocess.run(
            [sys.executable, "-X", "utf8", root / "verify_parent.py"],
            cwd=work, env={**os.environ, "PB_RUST_CHECK": client}, check=True,
        )


if __name__ == "__main__":
    main()
