CREATE TABLE IF NOT EXISTS instruments (
 id INTEGER PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL, category TEXT NOT NULL,
 room TEXT NOT NULL, servicing INTEGER NOT NULL DEFAULT 0, description TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS bookings (
 id INTEGER PRIMARY KEY AUTOINCREMENT, instrument INTEGER NOT NULL REFERENCES instruments(id),
 day TEXT NOT NULL, start INTEGER NOT NULL CHECK (start BETWEEN 480 AND 1170 AND start % 30 = 0),
 finish INTEGER NOT NULL CHECK (finish BETWEEN 510 AND 1200 AND finish % 30 = 0 AND finish > start),
 researcher TEXT NOT NULL, purpose TEXT NOT NULL, owner TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS schedule ON bookings(day,instrument,start,finish);
CREATE INDEX IF NOT EXISTS personal ON bookings(owner,day);
CREATE TRIGGER IF NOT EXISTS reserve_available BEFORE INSERT ON bookings BEGIN
 SELECT CASE WHEN (SELECT servicing FROM instruments WHERE id=NEW.instrument)=1
   THEN RAISE(ABORT,'maintenance') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM bookings WHERE instrument=NEW.instrument AND day=NEW.day
   AND start<NEW.finish AND finish>NEW.start) THEN RAISE(ABORT,'overlap') END;
END;

CREATE TABLE IF NOT EXISTS users (
 id INTEGER PRIMARY KEY, email TEXT NOT NULL COLLATE NOCASE UNIQUE,
 name TEXT NOT NULL, password TEXT, verified_at TEXT, remember_token TEXT,
 role TEXT NOT NULL DEFAULT 'member' CHECK(role IN ('member','admin'))
);
CREATE TABLE IF NOT EXISTS app_settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS social_accounts (
 provider TEXT NOT NULL, subject TEXT NOT NULL, user_id INTEGER NOT NULL REFERENCES users(id),
 PRIMARY KEY(provider,subject)
);
