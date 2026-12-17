from pathlib import Path
import sys
import tempfile
import threading
import hashlib
from playwright.sync_api import sync_playwright, expect

sys.path.insert(0, str(Path('../parent-deps').resolve()))
from cheroot.wsgi import Server
from parent import initialize, create_apps, credentials

out = Path("output/playwright")
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(dir=Path.cwd()) as location, sync_playwright() as playwright:
    root = Path(location)
    initialize(root)
    admin, child = create_apps(root, "127.0.0.1", 8765, 8766, credentials(root)[2])
    server = Server(("127.0.0.1", 0), admin, numthreads=4)
    server.prepare()
    port = server.socket.getsockname()[1]
    threading.Thread(target=server.serve, daemon=True).start()
    browser = playwright.chromium.launch()
    try:
        page = browser.new_page(viewport={"width":1366,"height":870})
        page.set_default_timeout(5000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(f"http://127.0.0.1:{port}/", wait_until="networkidle")
        print(page.locator("body").aria_snapshot()[:1150])
        page.screenshot(path=out / "desktop.png", full_page=True)
        page.set_viewport_size({"width":390,"height":844})
        page.screenshot(path=out / "mobile.png", full_page=True)
        page.get_by_role("button", name="连接孩子电脑").click()
        page.screenshot(path=out / "connect.png")
        page.get_by_role("button", name="生成配对码").click()
        expect(page.get_by_role("button", name="重新生成")).to_be_visible()
        code = page.locator("output").inner_text().replace(" ","")
        response = child.test_client().post("/pair", data=code)
        assert response.status_code == 200
        headers = {"Authorization": "Bearer " + response.text}
        report = {"Today":123,"Round":51,"Revision":0,"Command":0,"Lesson":"None","Game":"JJ-test.exe","Timing":"playing"}
        assert child.test_client().post("/sync", headers=headers, json=report).status_code == 200
        page.get_by_role("button", name="关闭").click()
        page.get_by_role("button", name="刷新状态").click()
        expect(page.get_by_text("正在计时", exact=True)).to_be_visible()
        page.set_viewport_size({"width":1080,"height":900})
        with page.expect_download() as downloaded:
            page.get_by_role("link", name="下载孩子端").click()
        assert downloaded.value.path().read_bytes() == Path("../../outputs/PinyinBreak-Setup.exe").read_bytes()
        page.get_by_role("button", name="增加每轮游戏时间").click()
        page.get_by_text("交替学习", exact=True).click()
        for file in ["../../outputs/拼音题库模板.csv","fixture-lesson.mp4"]:
            with page.expect_response("**/upload") as response:
                page.locator("input[type=file]").set_input_files(file)
            assert response.value.status == 200
            expect(page.locator("#upload")).to_have_attribute("aria-busy", "false")
        page.get_by_label("打字题库").select_option(label="拼音题库模板.csv")
        page.get_by_text("fixture-lesson.mp4",exact=True).click()
        page.get_by_role("button",name="发布设置").click()
        expect(page.locator("#notice")).to_contain_text("已发布")
        policy = child.test_client().post("/sync", headers=headers, json=report).get_json()["Policy"]
        assert policy["Minutes"] == 35 and policy["Mode"] == "Alternating" and policy["Bank"] and len(policy["Videos"]) == 1
        page.get_by_role("button",name="立即开始学习").click()
        page.get_by_role("button",name="确认",exact=True).click()
        expect(page.locator("#notice")).to_contain_text("操作已发送")
        page.screenshot(path=out / "online.png",full_page=True)
        assert not errors, errors
        print("PASS: install download, pairing, timer, cloud uploads, form preservation, publication and commands")
    finally:
        browser.close()
        server.stop()
