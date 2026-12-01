"""Run against a temporary SQLite file and a private instance of the built binary."""

import html
import json
import os
import re
import socket
import sqlite3
import subprocess
import tempfile
import time
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
from http.cookiejar import CookieJar
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
from urllib.error import HTTPError
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import HTTPCookieProcessor, Request, build_opener


class Browser:
    def __init__(self, addr):
        self.addr = addr
        self.cookies = CookieJar()
        self.http = build_opener(HTTPCookieProcessor(self.cookies))
        self.csrf = ""

    def call(self, method, path, data=None, csrf=True):
        headers = {"content-type": "application/json", "accept": "application/json"}
        if csrf:
            headers["x-csrf-token"] = self.csrf
        request = Request(
            "http://" + self.addr + path,
            method=method,
            headers=headers,
            data=json.dumps(data).encode() if data is not None else None,
        )
        try:
            response = self.http.open(request, timeout=10)
        except HTTPError as err:
            response = err
        with response:
            typ = response.headers.get_content_type()
            body = json.load(response) if typ == "application/json" else response.read()
            if isinstance(body, dict) and "csrf" in body:
                self.csrf = body["csrf"]
            return response.status, body


class Reservations(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            self.addr = "127.0.0.1:" + str(listener.getsockname()[1])
        self.browser = Browser(self.addr)
        self.db = self.tmp.name + "/lab.sqlite3"
        self.day = str(date.today() + timedelta(days=7))
        self.payload = {
            "instrument": 2,
            "day": self.day,
            "start": 540,
            "finish": 600,
            "researcher": "山田",
            "purpose": "試料観察",
        }
        self.env = dict(
            os.environ,
            LAB_ADDR=self.addr,
            LAB_DB=self.db,
            APP_URL="http://" + self.addr,
            LAB_MAIL_ENABLED="0",
            BCRYPT_ROUNDS="4",
            MAIL_MAILER="log",
        )
        self.start()
        self.addCleanup(self.stop)
        self.browser.call("GET", "/api/session")
        self.login_data = {
            "email": "member@example.org",
            "password": "example password for tests",
        }
        status, user = self.call(
            "POST", "/api/register", dict(self.login_data, name="山田", role="admin")
        )
        self.assertEqual(status, 201, user)
        self.assertEqual(user["user"]["role"], "member")

    def start(self):
        with open(Path(self.tmp.name, "server.log"), "ab") as log:
            self.server = subprocess.Popen(
                [str(Path("target/debug/labdeck").resolve())],
                env=self.env,
                stdout=log,
                stderr=log,
            )
        for _ in range(100):
            try:
                if self.call("GET", "/up")[0] == 200:
                    return
            except OSError:
                time.sleep(0.05)
        self.fail("server did not become ready")

    def stop(self):
        self.server.terminate()
        self.server.wait(timeout=10)

    def call(self, method, path, data=None):
        return self.browser.call(method, path, data)

    def another(self):
        browser = Browser(self.addr)
        browser.call("GET", "/api/session")
        return browser

    def test_conflicts_ownership_changes_and_persistence(self):
        path = "/api/bookings"
        with ThreadPoolExecutor(8) as pool:
            results = list(
                pool.map(lambda _: self.call("POST", path, self.payload), range(8))
            )
        self.assertEqual(sorted(s for s, _ in results), [201] + [409] * 7)
        booking = path + "/" + str(next(b["id"] for s, b in results if s == 201))
        other = self.another()
        self.assertEqual(
            other.call(
                "POST",
                "/api/register",
                {
                    "name": "別ユーザー",
                    "email": "other@example.org",
                    "password": "example password",
                },
            )[0],
            201,
        )
        self.assertEqual(other.call("DELETE", booking)[0], 403)
        self.assertEqual(other.call("PUT", booking, self.payload)[0], 403)
        adjacent = dict(self.payload, start=600, finish=630)
        self.assertEqual(other.call("POST", path, adjacent)[0], 201)
        self.assertEqual(self.call("PUT", booking, adjacent)[0], 409)
        self.stop()
        self.start()
        state = self.call("GET", "/api/state/" + self.day)[1]
        mine = [b for b in state["bookings"] if b["mine"]]
        self.assertEqual([(b["start"], b["finish"]) for b in mine], [(540, 600)])
        self.assertEqual(
            self.call("PUT", booking, dict(self.payload, finish=570))[0], 200
        )
        self.assertEqual(self.call("DELETE", booking)[0], 200)
        self.assertEqual(self.call("POST", path, self.payload)[0], 201)

    def member(self, name):
        browser = self.another()
        self.assertEqual(
            browser.call(
                "POST",
                "/api/register",
                {
                    "email": name + "@example.org",
                    "password": "another test password",
                    "name": name,
                },
            )[0],
            201,
        )
        return browser

    def operations(self, browser):
        status, board = browser.call("GET", "/api/state/" + self.day)
        self.assertEqual(status, 200, board)
        return board["ops"]

    def test_fifo_offers_expiry_notifications_and_claim(self):
        first = self.member("first")
        second = self.member("second")
        path = "/api/waitlist"
        booking = self.call("POST", "/api/bookings", self.payload)[1]["id"]
        join = {"booking": booking, "purpose": "順番待ち"}
        self.assertEqual(self.call("POST", path, join)[0], 409)
        a = first.call("POST", path, join)[1]["id"]
        self.assertEqual(first.call("POST", path, join)[0], 409)
        b = second.call("POST", path, join)[1]["id"]
        self.assertEqual(self.operations(second)["waits"][0]["position"], 2)
        self.assertEqual(self.call("DELETE", "/api/bookings/" + str(booking))[0], 200)
        self.assertEqual(self.operations(first)["waits"][0]["status"], "offered")
        self.assertEqual(self.call("POST", "/api/bookings", self.payload)[0], 409)
        self.assertEqual(second.call("POST", f"{path}/{a}/accept")[0], 409)
        # Advance the offered deadline to exercise expiry without a 15-minute wait.
        with sqlite3.connect(self.db) as db:
            db.execute("UPDATE waitlist SET deadline=unixepoch()-1 WHERE id=?", (a,))
        for _ in range(80):
            ops = self.operations(second)
            if ops["notices"] and ops["waits"][0]["status"] == "offered":
                break
            time.sleep(0.1)
        self.assertEqual(ops["waits"][0]["status"], "offered")
        self.assertEqual(len(ops["notices"]), 1)
        self.assertFalse(self.operations(self.browser)["notices"])
        self.assertEqual(first.call("POST", f"{path}/{a}/accept")[0], 409)
        with ThreadPoolExecutor(2) as pool:
            claims = list(
                pool.map(lambda _: second.call("POST", f"{path}/{b}/accept"), range(2))
            )
        self.assertEqual(sorted(s for s, _ in claims), [200, 409])
        self.assertEqual(self.operations(second)["waits"][0]["status"], "booked")
        self.assertEqual(self.operations(first)["waits"][0]["status"], "expired")

        # Moving a reservation can free its old slot. Declining hands it to the next person.
        slot = dict(self.payload, start=720, finish=780)
        booking = self.call("POST", "/api/bookings", slot)[1]["id"]
        join["booking"] = booking
        first_id = first.call("POST", path, join)[1]["id"]
        second_id = second.call("POST", path, join)[1]["id"]
        self.assertEqual(
            self.call(
                "PUT", f"/api/bookings/{booking}", dict(slot, start=780, finish=840)
            )[0],
            200,
        )
        self.assertEqual(self.operations(first)["waits"][0]["status"], "offered")
        self.assertEqual(second.call("DELETE", f"{path}/{first_id}")[0], 409)
        self.assertEqual(first.call("DELETE", f"{path}/{first_id}")[0], 200)
        self.assertEqual(self.operations(second)["waits"][0]["status"], "offered")
        self.assertEqual(second.call("POST", f"{path}/{second_id}/accept")[0], 200)

    def test_waitlist_subinterval_matches_original_device_and_day(self):
        colleague = self.member("colleague")
        booking = self.call(
            "POST", "/api/bookings", dict(self.payload, start=480, finish=720)
        )[1]["id"]
        join = {
            "booking": booking,
            "day": self.day,
            "instrument": 2,
            "start": 540,
            "finish": 600,
            "purpose": "希望の1時間",
        }
        for invalid, code in [
            ({"day": "2093-02-28"}, 409),
            ({"instrument": 3}, 409),
            ({"start": 450}, 422),
            ({"finish": 570, "start": 571}, 422),
            ({"finish": 615}, 422),
        ]:
            self.assertEqual(
                colleague.call("POST", "/api/waitlist", dict(join, **invalid))[0], code
            )
        status, row = colleague.call("POST", "/api/waitlist", join)
        self.assertEqual(status, 200)
        self.assertEqual(self.call("DELETE", f"/api/bookings/{booking}")[0], 200)
        self.assertEqual(
            self.call(
                "POST", "/api/bookings", dict(self.payload, start=600, finish=720)
            )[0],
            201,
        )
        self.assertEqual(
            colleague.call("POST", f"/api/waitlist/{row['id']}/accept")[0], 200
        )
        bookings = colleague.call("GET", "/api/state/" + self.day)[1]["bookings"]
        self.assertEqual(
            [(b["start"], b["finish"]) for b in bookings if b["mine"]], [(540, 600)]
        )

    def test_access_workflow_after_restart_and_manager_scope(self):
        reviewer = self.member("reviewer")
        applicant = self.member("applicant")
        guest = self.member("spectator")
        scope = "/api/instruments/1/manager"
        payload = dict(self.payload, instrument=1)
        self.assertEqual(applicant.call("POST", "/api/bookings", payload)[0], 403)
        self.assertEqual(
            reviewer.call("PUT", scope, {"email": "reviewer@example.org"})[0], 403
        )
        subprocess.run(
            ["target/debug/labdeck", "promote", self.login_data["email"]],
            env=self.env,
            check=True,
        )
        self.assertEqual(
            self.call("PUT", scope, {"email": "reviewer@example.org"})[0], 200
        )
        form = {
            "instrument": 1,
            "kind": "exception",
            "day": self.day,
            "reason": "担当者立会い",
        }
        status, response = applicant.call("POST", "/api/access", form)
        self.assertEqual(status, 200, response)
        rid = response["id"]
        self.assertEqual(applicant.call("POST", "/api/access", form)[0], 409)
        self.assertFalse(self.operations(guest)["requests"])
        self.stop()
        self.start()
        endpoint = f"/api/access/{rid}/decision"
        self.assertEqual(guest.call("POST", endpoint, {"approved": True})[0], 403)
        self.assertEqual(self.operations(reviewer)["requests"][0]["can_review"], 1)
        self.assertEqual(reviewer.call("POST", endpoint, {"approved": True})[0], 200)
        self.assertEqual(
            self.operations(applicant)["requests"][0]["status"], "approved"
        )
        self.assertEqual(reviewer.call("POST", endpoint, {"approved": False})[0], 409)
        self.assertEqual(applicant.call("POST", "/api/bookings", payload)[0], 201)
        tomorrow = str(date.fromisoformat(self.day) + timedelta(days=1))
        self.assertEqual(
            applicant.call("POST", "/api/bookings", dict(payload, day=tomorrow))[0], 403
        )
        form.update(kind="training", day="")
        rid = reviewer.call("POST", "/api/access", form)[1]["id"]
        endpoint = f"/api/access/{rid}/decision"
        self.assertEqual(reviewer.call("POST", endpoint, {"approved": True})[0], 403)
        self.assertEqual(self.call("POST", endpoint, {"approved": False})[0], 200)
        self.assertEqual(self.operations(reviewer)["requests"][0]["status"], "denied")
        rid = applicant.call("POST", "/api/access", form)[1]["id"]
        self.assertEqual(
            reviewer.call("POST", f"/api/access/{rid}/decision", {"approved": True})[0],
            200,
        )
        self.assertEqual(
            applicant.call("POST", "/api/bookings", dict(payload, day=tomorrow))[0], 201
        )
        with sqlite3.connect(self.db) as db:
            self.assertEqual(
                db.execute(
                    "SELECT count(*) FROM workflow_runs WHERE status='completed'"
                ).fetchone()[0],
                3,
            )

    def test_reports_calendar_boundaries_web_and_console(self):
        import csv
        import io

        month = "2093-02"
        day = month + "-28"
        for d in (day, "2093-01-31", "2093-03-01"):
            self.assertEqual(
                self.call("POST", "/api/bookings", dict(self.payload, day=d))[0], 201
            )
        path = "/api/reports/" + month
        self.assertEqual(self.another().call("GET", path)[0], 401)
        self.assertEqual(self.call("GET", "/api/reports/2093-13")[0], 422)
        rows = self.call("GET", path)[1]["rows"]
        self.assertEqual(len(rows), 6)
        self.assertEqual(sum(row["count"] for row in rows), 1)
        self.assertEqual(
            [(r["count"], r["minutes"]) for r in rows if r["code"] == "CEN-02"],
            [(1, 60)],
        )
        csv_bytes = self.call("GET", path + "/csv")[1]
        self.assertEqual(
            len(list(csv.reader(io.StringIO(csv_bytes.decode("utf-8-sig"))))), 7
        )
        out = subprocess.check_output(
            ["target/debug/labdeck", "lab:report", month], env=self.env, text=True
        )
        self.assertEqual(Path(out.strip()).read_bytes(), csv_bytes)
        self.assertGreaterEqual(
            len(list(Path(self.db).with_suffix(".reports").glob("*.csv"))), 2
        )

    def test_validation(self):
        for changes, expected in [
            ({"instrument": 6}, 409),
            ({"instrument": 900}, 404),
            ({"day": "2000-01-01"}, 422),
            ({"day": "2099-02-30"}, 422),
            ({"start": 450}, 422),
            ({"finish": 540}, 422),
            ({"finish": 601}, 422),
            ({"purpose": "a" * 161}, 422),
        ]:
            with self.subTest(changes=changes):
                status, _ = self.call(
                    "POST", "/api/bookings", dict(self.payload, **changes)
                )
                self.assertEqual(status, expected)
        self.assertEqual(
            self.another().call("POST", "/api/bookings", self.payload)[0], 401
        )

    def test_sessions_policy_and_roles(self):
        path = "/api/instruments/2/maintenance"
        guest = self.another()
        self.assertEqual(guest.call("GET", "/api/state/" + self.day)[0], 401)
        self.assertEqual(
            guest.call("POST", "/api/login", self.login_data, csrf=False)[0], 419
        )
        self.assertEqual(self.call("PUT", path, {"servicing": True})[0], 403)
        self.assertEqual(
            self.call("POST", "/api/bookings", dict(self.payload, researcher="偽名"))[
                0
            ],
            201,
        )
        self.assertEqual(
            guest.call("POST", "/api/login", dict(self.login_data, remember=True))[0],
            200,
        )
        session_cookie = next(c for c in guest.cookies if c.name == "labdeck_session")
        guest.cookies.clear(
            session_cookie.domain, session_cookie.path, session_cookie.name
        )
        records = guest.call("GET", "/api/state/" + self.day)[1]["bookings"]
        self.assertEqual([b["researcher"] for b in records if b["mine"]], ["山田"])
        subprocess.run(
            ["target/debug/labdeck", "promote", self.login_data["email"]],
            env=dict(os.environ, LAB_DB=self.db),
            check=True,
            stdout=subprocess.DEVNULL,
        )
        for servicing in [True, False]:
            self.assertEqual(self.call("PUT", path, {"servicing": servicing})[0], 200)
            self.assertEqual(
                self.call(
                    "POST", "/api/bookings", dict(self.payload, start=660, finish=690)
                )[0],
                409 if servicing else 201,
            )
        change = {
            "current_password": "invalid password",
            "password": "updated passphrase",
        }
        self.assertEqual(self.call("PUT", "/api/password", change)[0], 422)
        change["current_password"] = self.login_data["password"]
        self.assertEqual(self.call("PUT", "/api/password", change)[0], 200)
        self.assertEqual(guest.call("GET", "/api/state/" + self.day)[0], 401)
        self.assertEqual(self.call("POST", "/api/logout")[0], 200)
        self.assertEqual(self.call("GET", "/api/state/" + self.day)[0], 401)
        self.assertEqual(self.call("POST", "/api/login", self.login_data)[0], 422)
        self.assertEqual(
            self.call(
                "POST", "/api/login", dict(self.login_data, password=change["password"])
            )[0],
            200,
        )

    def test_favorites_are_private_persistent_and_idempotent(self):
        other = self.member("colleague")
        path = "/api/instruments/3/favorite"
        for _ in range(2):
            self.assertEqual(self.call("PUT", path, {"saved": True})[0], 200)
        self.assertEqual(self.operations(self.browser)["favorites"], [3])
        self.assertEqual(self.operations(other)["favorites"], [])
        self.stop()
        self.start()
        self.assertEqual(self.operations(self.browser)["favorites"], [3])
        self.assertEqual(
            self.call("PUT", "/api/instruments/999/favorite", {"saved": True})[0], 404
        )
        self.assertEqual(self.call("PUT", path, {"saved": False})[0], 200)
        self.assertEqual(self.operations(self.browser)["favorites"], [])

    def test_migrations_adopt_existing_database(self):
        self.stop()
        self.db = self.tmp.name + "/legacy.sqlite3"
        self.env["LAB_DB"] = self.db
        with sqlite3.connect(self.db) as legacy:
            legacy.executescript(Path("database/schema.sql").read_text())
            legacy.executescript(Path("database/instruments.sql").read_text())
            legacy.execute(
                "INSERT INTO bookings(instrument,day,start,finish,researcher,purpose,owner) VALUES(2,?,540,600,'利用者','継続予約','sample')",
                (self.day,),
            )
        self.start()
        browser = self.member("newmember")
        status, state = browser.call("GET", "/api/state/" + self.day)
        self.assertEqual(status, 200)
        self.assertEqual([r["purpose"] for r in state["bookings"]], ["継続予約"])
        self.assertFalse(state["bookings"][0]["mine"])
        self.assertEqual(len(state["instruments"]), 6)
        by_code = {d["code"]: d for d in state["instruments"]}
        self.assertIn("HPLC", by_code["HPL-03"]["aliases"])
        with sqlite3.connect(self.db) as upgraded:
            self.assertTrue(
                upgraded.execute("SELECT count(*) FROM migrations").fetchone()[0]
            )
            self.assertEqual(
                upgraded.execute("PRAGMA foreign_key_check").fetchall(), []
            )

    def test_legacy_owner_claim(self):
        key = str(uuid.uuid4())
        with sqlite3.connect(self.db) as db:
            db.execute(
                "INSERT INTO bookings(instrument,day,start,finish,researcher,purpose,owner) VALUES(?,?,?,?,?,?,?)",
                (1, self.day, 600, 630, "旧利用者", "旧予約", key),
            )
        path = "/api/bookings/claim"
        self.assertEqual(self.call("POST", path, {"key": "sample"})[0], 422)
        self.assertEqual(
            self.call("POST", path, {"key": str(uuid.uuid4())})[1]["count"], 0
        )
        for expected in [1, 0]:
            self.assertEqual(
                self.call("POST", path, {"key": key})[1]["count"], expected
            )
        owned = [
            b
            for b in self.call("GET", "/api/state/" + self.day)[1]["bookings"]
            if b["mine"]
        ]
        self.assertEqual([b["researcher"] for b in owned], ["旧利用者"])

    def test_email_verification_and_single_use_reset(self):
        self.stop()
        self.env.update(
            LAB_MAIL_ENABLED="1",
            MAIL_MAILER="log",
            RUST_LOG="laravel::mail=debug",
            LOG_STDERR_LEVEL="debug",
        )
        self.start()
        self.assertEqual(self.call("POST", "/api/verify-email")[0], 200)
        verify = self.mail_link("verify-email")
        self.assertEqual(self.call("GET", verify.path + "?" + verify.query)[0], 200)
        self.assertTrue(self.call("GET", "/api/session")[1]["user"]["verified"])
        self.assertEqual(self.call("POST", "/api/logout")[0], 200)
        self.assertEqual(
            self.call(
                "POST", "/api/forgot-password", {"email": self.login_data["email"]}
            )[0],
            200,
        )
        reset = self.mail_link("reset-password")
        form = {
            "email": self.login_data["email"],
            "token": reset.path.split("/")[-1],
            "password": "changed by reset",
        }
        self.assertEqual(self.call("POST", "/api/reset-password", form)[0], 200)
        self.assertEqual(self.call("POST", "/api/reset-password", form)[0], 422)
        self.assertEqual(
            self.call(
                "POST",
                "/api/login",
                {"email": form["email"], "password": form["password"]},
            )[0],
            200,
        )

    def mail_link(self, path):
        # Read the framework's development mail transport, confined to this temporary directory.
        pattern = r"http://" + re.escape(self.addr) + "/" + path + r"""/[^\s<"\\]+"""
        for _ in range(30):
            links = re.findall(pattern, Path(self.tmp.name, "server.log").read_text())
            if links:
                return urlsplit(html.unescape(links[-1]))
            time.sleep(0.05)
        self.fail("No test email link for " + path)

    def test_social_login_uses_provider_identity(self):
        class MockGithub(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def respond(self, obj):
                self.send_response(200)
                self.send_header("Content-type", "application/json")
                self.end_headers()
                self.wfile.write(json.dumps(obj).encode())

            def do_POST(self):
                self.respond({"access_token": "fixture-token", "token_type": "bearer"})

            def do_GET(self):
                if self.path.startswith("/login/oauth/authorize?"):
                    params = parse_qs(urlsplit(self.path).query)
                    callback = (
                        params["redirect_uri"][0]
                        + "?"
                        + urlencode(
                            {"state": params["state"][0], "code": "fixture-code"}
                        )
                    )
                    self.send_response(302)
                    self.send_header("Location", callback)
                    self.end_headers()
                elif self.path == "/api/v3/user":
                    self.respond(
                        {"id": 717, "name": "GitHub利用者", "login": "researcher"}
                    )
                elif self.path == "/api/v3/user/emails":
                    self.respond(
                        [
                            {
                                "email": "oauth@example.org",
                                "verified": True,
                                "primary": True,
                            }
                        ]
                    )
                else:
                    self.send_error(404)

        with ThreadingHTTPServer(("127.0.0.1", 0), MockGithub) as fake:
            thread = Thread(target=fake.serve_forever, daemon=True)
            thread.start()
            try:
                self.stop()
                self.env.update(
                    GITHUB_CLIENT_ID="fixture",
                    GITHUB_CLIENT_SECRET="fixture-secret",
                    GITHUB_URL="http://127.0.0.1:" + str(fake.server_port),
                )
                self.start()
                browser = self.another()
                self.assertIn(
                    "github", browser.call("GET", "/api/session")[1]["providers"]
                )
                for _ in range(2):
                    self.assertEqual(
                        browser.call("GET", "/auth/github/redirect")[0], 200
                    )
                    account = browser.call("GET", "/api/session")[1]["user"]
                    self.assertEqual(account["email"], "oauth@example.org")
                    self.assertTrue(account["verified"])
                    self.assertEqual(browser.call("POST", "/api/logout")[0], 200)
                with sqlite3.connect(self.db) as db:
                    self.assertEqual(
                        db.execute("SELECT count(*) FROM social_accounts").fetchone()[
                            0
                        ],
                        1,
                    )
            finally:
                fake.shutdown()
                thread.join()


if __name__ == "__main__":
    unittest.main()
