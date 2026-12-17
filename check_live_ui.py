from pathlib import Path
from playwright.sync_api import sync_playwright, expect

with sync_playwright() as playwright:
    browser = playwright.chromium.launch()
    try:
        page = browser.new_page(viewport={"width":1366,"height":870})
        page.set_default_timeout(12000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("response", lambda response: errors.append(response.status) if response.status >= 400 else None)
        page.goto("http://127.0.0.1:8765/", wait_until="networkidle")
        expect(page.get_by_role("heading", name="家庭控制台")).to_be_visible()
        with page.expect_response("**/status") as status:
            page.get_by_role("button", name="刷新状态").click()
        assert status.value.status == 200
        print("Device:", page.locator("#online").inner_text())
        page.screenshot(path="output/playwright/live.png",full_page=True)
        with page.expect_download() as downloaded:
            page.get_by_role("link", name="下载孩子端").click()
        assert downloaded.value.path().read_bytes() == Path("../../outputs/PinyinBreak-Setup.exe").read_bytes()
        page.get_by_role("button", name="如何设置游戏").click()
        expect(page.locator("code")).to_have_text(r"C:\Users\Public\Desktop\JJ斗地主.lnk")
        page.get_by_role("button", name="关闭").click()
        page.set_viewport_size({"width":390,"height":844})
        page.locator(".device-info button").click()
        expect(page.get_by_role("button", name="生成配对码")).to_be_visible()
        assert not errors, len(errors)
        print("Live dashboard, sync, game setup, download and mobile pairing dialog OK")
    finally:
        browser.close()
