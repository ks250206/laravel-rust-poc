"""Browser regression tests. Run after cargo build with Python Playwright and Chromium."""

import os
import shutil
import unittest

import reservations
from playwright.sync_api import expect, sync_playwright


class BookingJourney(unittest.TestCase):
    def setUp(self):
        app = reservations.Reservations()
        self.addCleanup(app.doCleanups)
        app.setUp()
        self.app = app
        self.competitor = app.member("colleague")
        playwright = sync_playwright().start()
        self.addCleanup(playwright.stop)
        browser = playwright.chromium.launch(
            executable_path=os.environ.get("CHROMIUM_BIN") or shutil.which("chromium")
        )
        self.addCleanup(browser.close)
        self.page = browser.new_page(
            viewport={"width": 1360, "height": 920}, locale="ja-JP"
        )
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.goto("http://" + app.addr, wait_until="domcontentloaded")
        self.page.get_by_label("メールアドレス").fill(app.login_data["email"])
        self.page.get_by_label("パスワード", exact=True).fill(
            app.login_data["password"]
        )
        self.page.get_by_role("button", name="ログイン", exact=True).click()
        expect(
            self.page.get_by_role("heading", name="装置予約ダッシュボード")
        ).to_be_visible()

    def tearDown(self):
        self.assertEqual(self.errors, [])

    def search(self, device, duration):
        form = self.page.locator("[data-finder]")
        form.get_by_label("利用日").fill(self.app.day)
        form.get_by_label("利用時間").select_option(str(duration))
        form.get_by_label("装置", exact=True).select_option(str(device))
        form.get_by_role("button").click()
        expect(self.page.locator(".results-heading")).to_contain_text(
            str(duration) + "分"
        )

    def test_find_book_change_cancel(self):
        p = self.page
        self.search(2, 90)
        p.get_by_label("高速冷却遠心機の利用枠").select_option("660")
        p.get_by_role("button", name="この枠を予約").click()
        dialog = p.get_by_role("dialog")
        expect(dialog.get_by_label("利用日")).to_have_value(self.app.day)
        expect(dialog.get_by_label("終了", exact=True)).to_have_value("750")
        dialog.get_by_label("利用目的").fill("遠心分離")
        dialog.get_by_role("button", name="予約を確定").click()
        expect(p.locator(".receipt")).to_contain_text("11:00–12:30")
        p.get_by_role("button", name="この予約を確認").click()
        with p.expect_download() as event:
            dialog.get_by_role("button", name="カレンダーに保存", exact=False).click()
        download = event.value
        self.assertTrue(download.suggested_filename.endswith(".ics"))
        calendar = download.path().read_bytes()
        self.assertIn(
            ("DTSTART:" + self.app.day.replace("-", "") + "T020000Z").encode(), calendar
        )
        self.assertIn(b"END:VCALENDAR\r\n", calendar)
        dialog.get_by_role("button", name="予約を変更").click()
        expect(dialog.get_by_label("終了", exact=True)).to_have_value("750")
        dialog.get_by_label("終了", exact=True).select_option("780")
        dialog.get_by_role("button", name="変更を保存").click()
        expect(p.locator(".receipt")).to_contain_text("11:00–13:00")
        p.get_by_role("button", name="この予約を確認").click()
        dialog.get_by_role("button", name="予約を取り消す").click()
        expect(dialog).to_contain_text("11:00–13:00")
        dialog.get_by_role("button", name="予約詳細に戻る").click()
        dialog.get_by_role("button", name="予約を取り消す").click()
        dialog.get_by_role("button", name="取り消しを確定").click()
        expect(p.get_by_text("利用予定の予約はありません。")).to_be_visible()
        p.go_back(wait_until="domcontentloaded")
        expect(p.locator("[name=duration]")).to_have_value("90")
        expect(p.get_by_label("利用日")).to_have_value(self.app.day)

    def test_conflict_does_not_substitute_another_time(self):
        p = self.page
        self.search(2, 60)
        p.get_by_label("高速冷却遠心機の利用枠").select_option("600")
        p.get_by_role("button", name="この枠を予約").click()
        dialog = p.get_by_role("dialog")
        expect(dialog.get_by_label("終了", exact=True)).to_have_value("660")
        status, _ = self.competitor.call(
            "POST", "/api/bookings", dict(self.app.payload, start=630, finish=660)
        )
        self.assertEqual(status, 201)
        dialog.get_by_label("利用目的").fill("申込時刻の競合")
        dialog.get_by_role("button", name="予約を確定").click()
        expect(dialog.get_by_role("button", name="予約を確定")).to_be_disabled()
        expect(dialog.get_by_label("開始", exact=True)).to_have_value("")
        expect(dialog.get_by_label("利用目的")).to_have_value("申込時刻の競合")
        dialog.get_by_label("開始", exact=True).select_option("660")
        dialog.get_by_role("button", name="予約を確定").click()
        expect(p.locator(".receipt")).to_contain_text("11:00")

    def test_mobile_access_and_waitlist(self):
        p = self.page
        p.set_viewport_size({"width": 360, "height": 800})
        self.search(1, 60)
        p.get_by_role("button", name="利用資格を申請").click()
        dialog = p.get_by_role("dialog")
        dialog.get_by_label("申請種別").select_option("exception")
        expect(dialog.get_by_label("利用日")).to_have_value(self.app.day)
        dialog.get_by_label("講習の受講日・申請理由").fill("担当者と観察")
        dialog.get_by_role("button", name="申請する").click()
        expect(p.get_by_role("heading", name="自分の申請")).to_be_visible()
        p.go_back(wait_until="domcontentloaded")
        expect(p.get_by_text("申請を審査中")).to_be_visible()
        status, _ = self.competitor.call(
            "POST", "/api/bookings", dict(self.app.payload, start=480, finish=1200)
        )
        self.assertEqual(status, 201)
        p.get_by_label("装置", exact=True).select_option("2")
        p.get_by_role("button", name="条件を更新").click()
        p.get_by_role("button", name="キャンセル待ちの枠を見る").click()
        dialog.get_by_label("希望する利用枠").select_option(label="10:00 – 11:00")
        dialog.get_by_label("利用目的").fill("キャンセル時の利用")
        dialog.get_by_role("button", name="登録する").click()
        expect(
            p.get_by_role("heading", name="キャンセル待ち", exact=True)
        ).to_be_visible()
        expect(p.get_by_text("順番待ち", exact=False)).to_be_visible()
        expect(p.locator(".bookrow").first).to_contain_text("10:00–11:00")
        p.get_by_role("button", name="メニュー").click()
        p.get_by_role("link", name="月次レポート").click()
        expect(p.get_by_role("heading", name="装置別の予約時間")).to_be_visible()
        self.assertTrue(
            p.evaluate("document.documentElement.scrollWidth <= innerWidth")
        )


if __name__ == "__main__":
    unittest.main()
