"""Run against a temporary SQLite file and a private instance of the built binary."""
import json
import os
import socket
import subprocess
import tempfile
import time
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen


class Reservations(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            self.addr = "127.0.0.1:" + str(listener.getsockname()[1])
        self.key = str(uuid.uuid4())
        self.day = str(date.today() + timedelta(days=7))
        self.payload = dict(instrument=1, day=self.day, start=540, finish=600,
                            researcher="山田", purpose="試料観察")
        self.start()
        self.addCleanup(self.stop)

    def start(self):
        self.server = subprocess.Popen(
            [str(Path("target/debug/labdeck").resolve())],
            env=dict(os.environ, LAB_ADDR=self.addr, LAB_DB=self.tmp.name + "/lab.sqlite3"),
            stdout=subprocess.DEVNULL,
        )
        for _ in range(100):
            try:
                if self.call("GET", "/up")[0] == 200:
                    return
            except OSError:
                time.sleep(.05)
        self.fail("server did not become ready")

    def stop(self):
        self.server.terminate()
        self.server.wait(timeout=10)

    def call(self, method, path, data=None, key=None):
        request = Request("http://" + self.addr + path, method=method,
                          headers={"content-type": "application/json",
                                   "x-lab-key": self.key if key is None else key},
                          data=json.dumps(data).encode() if data else None)
        try:
            response = urlopen(request, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            body = response.read()
            return response.status, json.loads(body) if path.startswith("/api") else body

    def test_conflicts_ownership_changes_and_persistence(self):
        path = "/api/bookings"
        with ThreadPoolExecutor(8) as pool:
            results = list(pool.map(lambda _: self.call("POST", path, self.payload), range(8)))
        self.assertEqual(sorted(s for s, _ in results), [201] + [409] * 7)
        booking = path + "/" + str(next(b["id"] for s, b in results if s == 201))
        other = str(uuid.uuid4())
        self.assertEqual(self.call("DELETE", booking, key=other)[0], 409)
        self.assertEqual(self.call("PUT", booking, self.payload, other)[0], 409)
        adjacent = dict(self.payload, start=600, finish=630)
        self.assertEqual(self.call("POST", path, adjacent, other)[0], 201)
        self.assertEqual(self.call("PUT", booking, adjacent)[0], 409)
        self.stop()
        self.start()
        state = self.call("GET", "/api/state/" + self.day)[1]
        mine = [b for b in state["bookings"] if b["mine"]]
        self.assertEqual([(b["start"], b["finish"]) for b in mine], [(540, 600)])
        self.assertEqual(self.call("PUT", booking, dict(self.payload, finish=570))[0], 200)
        self.assertEqual(self.call("DELETE", booking)[0], 200)
        self.assertEqual(self.call("POST", path, self.payload)[0], 201)

    def test_validation(self):
        for changes, expected in [
            (dict(instrument=6), 409), (dict(instrument=900), 404),
            (dict(day="2000-01-01"), 422), (dict(day="2099-02-30"), 422),
            (dict(start=450), 422), (dict(finish=540), 422), (dict(finish=601), 422),
            (dict(researcher=" "), 422), (dict(purpose="a" * 161), 422),
        ]:
            with self.subTest(changes=changes):
                status, _ = self.call("POST", "/api/bookings", dict(self.payload, **changes))
                self.assertEqual(status, expected)
        self.assertEqual(self.call("POST", "/api/bookings", self.payload, key="sample")[0], 401)


if __name__ == "__main__":
    unittest.main()
