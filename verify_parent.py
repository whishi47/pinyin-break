from io import BytesIO
from pathlib import Path
import re
import subprocess
import tempfile
import threading

from cheroot.ssl.builtin import BuiltinSSLAdapter
from cheroot.wsgi import Server
from parent import create_apps, credentials, initialize


with tempfile.TemporaryDirectory(dir=Path.cwd()) as location:
    root = Path(location)
    initialize(root)
    cert, key, fingerprint = credentials(root)
    admin, child = create_apps(root, "127.0.0.1", 8765, 8766, fingerprint)
    with admin.test_client() as session:
        def page():
            return session.get("/").get_data(as_text=True)

        csrf = re.search(r'name="csrf" value="([^"]+)', page()).group(1)
        assert session.post("/command", data={"action": "start"}).status_code == 403
        assert child.test_client().post("/sync", json={}).status_code == 401
        print("Passed: unpaired client and CSRF rejection", flush=True)
        for path, label in [
            (Path("../../outputs/拼音题库模板.csv"), "fixture.csv"),
            (Path("fixture-lesson.mp4"), "fixture.mp4"),
        ]:
            result = session.post("/upload", data={"csrf": csrf, "file": (BytesIO(path.read_bytes()), label)})
            assert result.status_code == 200, result.get_data(as_text=True)
        form = page()
        bank = re.search(r'<option value="([a-f0-9]{64})">fixture.csv', form).group(1)
        video = re.search(r'name="video" value="([a-f0-9]{64})"', form).group(1)
        assert session.post("/publish", data={"csrf": csrf, "minutes": "17", "practice": "15",
                                             "mode": "Alternating", "bank": bank, "video": video}).status_code == 200
        assert session.post("/command", data={"csrf": csrf, "action": "start"}).status_code == 200
        code = re.search(r'spellcheck="false">(.*?)</textarea>', page()).group(1)
        endpoint = code.rsplit("|", 1)[0] + "|"
        code = session.post("/pair-code", data={"csrf": csrf}).get_json()["code"]
        incorrect = "11111111" if code != "11111111" else "22222222"
        for _ in range(5):
            assert child.test_client().post("/pair", data=incorrect).status_code == 403
        assert child.test_client().post("/pair", data=code).status_code == 403
        code = session.post("/pair-code", data={"csrf": csrf}).get_json()["code"]
        peer = Server(("127.0.0.1", 0), child, numthreads=3)
        peer.ssl_adapter = BuiltinSSLAdapter(str(cert), str(key))
        peer.prepare()
        port = peer.socket.getsockname()[1]
        endpoint = endpoint.replace(":8766|", f":{port}|")
        service = threading.Thread(target=peer.serve, daemon=True)
        service.start()
        try:
            fixture = str(Path("RemoteVerify.exe").resolve())
            subprocess.run([fixture, str(root / "client")], input=endpoint + "\n" + code + "\n", text=True, timeout=22, check=True)
            assert child.test_client().post("/pair", data=code).status_code == 403
            assert session.get("/status").get_json()["status"]["Game"] == "FixtureGame.exe"
            print("Passed: one-time pairing, attempt limit, replay rejection and game status", flush=True)
            assert "1 分 13 秒" in page()
            assert "上一条操作已收到" in page()
            print("Passed: dashboard displays actual device state and action delivery", flush=True)
        finally:
            peer.stop()
            service.join(timeout=4)
