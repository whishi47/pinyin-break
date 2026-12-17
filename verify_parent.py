from io import BytesIO
from pathlib import Path
import re
import os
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
        for subject in ("Math","English","General"):
            name="questions-"+subject+".csv"
            content=Path("src/"+{"Math":"math","English":"english","General":"general"}[subject]+".csv").read_bytes()
            result=session.post("/upload",data={"csrf":csrf,"file":(BytesIO(content),name)})
            assert result.status_code==200,result.get_data(as_text=True)
            import hashlib
            identity=hashlib.sha256(content).hexdigest()
            args={"csrf":csrf,"minutes":"17","practice":"6","mode":"Typing","subject":subject,"bank":identity}
            assert session.post("/publish",data=args).status_code==200
            assert session.get("/status").get_json()["policy"]["Subject"]==subject
            assert session.post("/publish",data={**args,"subject":"Pinyin"}).status_code==400
        assert session.post("/publish",data={**args,"subject":"Unknown"}).status_code==400
        print("Passed: math, English and general question upload, publish, subject mismatch and invalid subject rejection",flush=True)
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
            client = os.environ.get("PB_RUST_CHECK")
            args = [client, "--ignored", "--exact", "app::checks::cloud_roundtrip", "--nocapture"] if client else [str(Path("RemoteVerify.exe").resolve()), str(root / "client")]
            subprocess.run(args, input=endpoint + "\n" + code + "\n", text=True, timeout=25, check=True, env={**os.environ,"PB_FIXTURE_DIR":str(root / "client")})
            assert child.test_client().post("/pair", data=code).status_code == 403
            assert session.get("/status").get_json()["status"]["Game"] == "FixtureGame.exe"
            print("Passed: one-time pairing, attempt limit, replay rejection and game status", flush=True)
            assert "1 分 13 秒" in page()
            assert "上一条操作已收到" in page()
            print("Passed: dashboard displays actual device state and action delivery", flush=True)
            if client:
                code = re.search(r'spellcheck="false">(.*?)</textarea>', page()).group(1)
                code = code.replace(":8766|", f":{port}|")
                for subject in ("Math","English","General"):
                    content=Path("src/"+{"Math":"math","English":"english","General":"general"}[subject]+".csv").read_bytes()
                    identity=hashlib.sha256(content).hexdigest()
                    args={"csrf":csrf,"minutes":"17","practice":"6","mode":"Typing","subject":subject,"bank":identity}
                    assert session.post("/publish",data=args).status_code==200
                    subprocess.run([client,"--ignored","--exact","app::checks::generic_cloud","--nocapture"],input=code+"\n"+subject+"\n",text=True,timeout=15,check=True,env={**os.environ,"PB_FIXTURE_DIR":str(root/"client")})
                print("Passed: three subjects delivered through real local HTTPS and answered to completion",flush=True)
                from werkzeug.datastructures import MultiDict
                # 两份不同内容的视频验证真实下载顺序；额外字节不参与本测试的播放流程。
                content=Path("fixture-lesson.mp4").read_bytes()+b"chapter-two"
                assert session.post("/upload",data={"csrf":csrf,"file":(BytesIO(content),"chapter-two.mp4")}).status_code==200
                second=hashlib.sha256(content).hexdigest()
                base={"csrf":csrf,"minutes":"17","practice":"6","mode":"Alternating","subject":"Pinyin","tasks_configured":"1"}
                assert session.post("/publish",data=base).status_code==400
                assert session.post("/publish",data={**base,"tasks":"Math"}).status_code==400
                assert session.post("/publish",data=MultiDict([*base.items(),("tasks","Pinyin"),("tasks","Video")])).status_code==400
                for tasks in (["Pinyin","Video"],["Math","English"]):
                    form=MultiDict([*base.items()]+[("tasks",task) for task in tasks]+([("video",second),("video",video)] if "Video" in tasks else []))
                    assert session.post("/publish",data=form).status_code==200
                    policy=session.get("/status").get_json()["policy"]
                    assert policy["Tasks"]==tasks
                    if "Video" in tasks:
                        assert policy["Videos"]==[second,video]
                        rendered=page()
                        assert rendered.index('name="video" value="'+second+'"')<rendered.index('name="video" value="'+video+'"')
                    subprocess.run([client,"--ignored","--exact","app::checks::task_cloud","--nocapture"],input=code+"\n"+",".join(tasks)+"\n",text=True,timeout=15,check=True,env={**os.environ,"PB_FIXTURE_DIR":str(root/"client")})
                print("Passed: task validation, mixed tasks without video, chapter order and native rotation via HTTPS",flush=True)
                subprocess.run([client,"--ignored","--exact","app::checks::library_exchange","--nocapture"],input=code+"\n",text=True,timeout=30,check=True,env={**os.environ,"PB_FIXTURE_DIR":str(root/"client")})
                assert "学习端题库.csv" in page()
                assert "unit/02.mp4" in page()
                print("Passed: both import directions share the same real server library without publishing a new learning plan",flush=True)
        finally:
            peer.stop()
            service.join(timeout=4)
