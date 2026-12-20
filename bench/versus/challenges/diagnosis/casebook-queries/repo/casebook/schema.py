"""SQLite schema used by the offline service."""
import sqlite3

SCHEMA = '''
CREATE TABLE cases (
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, status TEXT NOT NULL,
  priority INTEGER NOT NULL, owner_id INTEGER NOT NULL
);
CREATE TABLE case_access (
  case_id INTEGER NOT NULL REFERENCES cases(id),
  user_id INTEGER NOT NULL,
  PRIMARY KEY(case_id, user_id)
);
CREATE TABLE contacts (
  id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL REFERENCES cases(id),
  name TEXT NOT NULL, role TEXT NOT NULL
);
CREATE TABLE attachments (
  id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL REFERENCES cases(id),
  filename TEXT NOT NULL, media_type TEXT NOT NULL
);
CREATE TABLE activities (
  id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL REFERENCES cases(id),
  kind TEXT NOT NULL, message TEXT NOT NULL
);
CREATE INDEX access_user ON case_access(user_id, case_id);
CREATE INDEX contacts_case ON contacts(case_id, id);
CREATE INDEX attachments_case ON attachments(case_id, id);
CREATE INDEX activities_case ON activities(case_id, id);
CREATE INDEX cases_status ON cases(status, id);
'''


def connect(path=':memory:'):
    db = sqlite3.connect(path)
    db.row_factory = sqlite3.Row
    db.execute('PRAGMA foreign_keys=ON')
    return db


def create(db):
    db.executescript(SCHEMA)
