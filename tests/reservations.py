"""Run against a temporary SQLite file and a private instance of the built binary."""

import html
import json
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread
from urllib.parse import parse_qs, urlencode, urlsplit
import os
import socket
import sqlite3
from http.cookiejar import CookieJar
import subprocess
import tempfile
import time
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, build_opener, HTTPCookieProcessor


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
        self.payload = dict(
            instrument=1,
            day=self.day,
            start=540,
            finish=600,
            researcher="山田",
            purpose="試料観察",
        )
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
                dict(
                    name="別ユーザー",
                    email="other@example.org",
                    password="example password",
                ),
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

    def test_validation(self):
        for changes, expected in [
            (dict(instrument=6), 409),
            (dict(instrument=900), 404),
            (dict(day="2000-01-01"), 422),
            (dict(day="2099-02-30"), 422),
            (dict(start=450), 422),
            (dict(finish=540), 422),
            (dict(finish=601), 422),
            (dict(purpose="a" * 161), 422),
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
        path = "/api/instruments/1/maintenance"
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
        change = dict(
            current_password="invalid password", password="updated passphrase"
        )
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

    def test_legacy_owner_claim(self):
        key = str(uuid.uuid4())
        with sqlite3.connect(self.db) as db:
            db.execute(
                "INSERT INTO bookings(instrument,day,start,finish,researcher,purpose,owner) VALUES(?,?,?,?,?,?,?)",
                (1, self.day, 600, 630, "旧利用者", "旧予約", key),
            )
        path = "/api/bookings/claim"
        self.assertEqual(self.call("POST", path, dict(key="sample"))[0], 422)
        self.assertEqual(
            self.call("POST", path, dict(key=str(uuid.uuid4())))[1]["count"], 0
        )
        for expected in [1, 0]:
            self.assertEqual(
                self.call("POST", path, dict(key=key))[1]["count"], expected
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
        form = dict(
            email=self.login_data["email"],
            token=reset.path.split("/")[-1],
            password="changed by reset",
        )
        self.assertEqual(self.call("POST", "/api/reset-password", form)[0], 200)
        self.assertEqual(self.call("POST", "/api/reset-password", form)[0], 422)
        self.assertEqual(
            self.call(
                "POST",
                "/api/login",
                dict(email=form["email"], password=form["password"]),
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
