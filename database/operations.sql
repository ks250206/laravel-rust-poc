ALTER TABLE instruments ADD COLUMN manager_id INTEGER REFERENCES users(id);
CREATE TABLE access_requests (
 id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), instrument INTEGER NOT NULL REFERENCES instruments(id),
 kind TEXT NOT NULL CHECK(kind IN ('training','exception')), day TEXT NOT NULL,
 reason TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','approved','denied')),
 decision INTEGER, reviewer INTEGER REFERENCES users(id), created_at INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE UNIQUE INDEX active_request ON access_requests(user_id,instrument,kind,day) WHERE status IN ('pending','approved');
CREATE TABLE waitlist (
 id INTEGER PRIMARY KEY, instrument INTEGER NOT NULL REFERENCES instruments(id), user_id INTEGER NOT NULL REFERENCES users(id),
 day TEXT NOT NULL, start INTEGER NOT NULL, finish INTEGER NOT NULL, purpose TEXT NOT NULL,
 status TEXT NOT NULL DEFAULT 'waiting' CHECK(status IN ('waiting','offered','booked','withdrawn','expired')),
 deadline INTEGER, created_at INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE UNIQUE INDEX active_wait ON waitlist(user_id,instrument,day,start,finish) WHERE status IN ('waiting','offered');
CREATE INDEX wait_order ON waitlist(status,instrument,day,id);
CREATE TABLE notices (
 id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), event_key TEXT NOT NULL UNIQUE,
 message TEXT NOT NULL, created_at INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE TABLE activity (id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL);
INSERT INTO activity VALUES(1,0);
CREATE TRIGGER booking_changed AFTER INSERT ON bookings BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER booking_removed AFTER DELETE ON bookings BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER wait_new AFTER INSERT ON waitlist BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER booking_updated AFTER UPDATE ON bookings BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER wait_changed AFTER UPDATE ON waitlist BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER request_changed AFTER UPDATE ON access_requests BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER request_new AFTER INSERT ON access_requests BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER device_changed AFTER UPDATE ON instruments BEGIN UPDATE activity SET version=version+1; END;
CREATE TRIGGER notice_new AFTER INSERT ON notices BEGIN UPDATE activity SET version=version+1; END;
CREATE TABLE pending_notices (
 event_key TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), message TEXT NOT NULL
);
CREATE TRIGGER offer_notice AFTER UPDATE OF status ON waitlist WHEN NEW.status='offered' BEGIN
 INSERT OR IGNORE INTO pending_notices VALUES('offer-'||NEW.id, NEW.user_id,
 (SELECT name FROM instruments WHERE id=NEW.instrument)||' の予約枠が空きました。期限内に「予約を確定」を選んでください。');
END;
CREATE TRIGGER decision_notice AFTER UPDATE OF status ON access_requests WHEN NEW.status IN ('approved','denied') BEGIN
 INSERT OR IGNORE INTO pending_notices VALUES('decision-'||NEW.id, NEW.user_id,
 (SELECT name FROM instruments WHERE id=NEW.instrument)||' の申請が'||CASE NEW.status WHEN 'approved' THEN '承認' ELSE '却下' END||'されました。');
END;
