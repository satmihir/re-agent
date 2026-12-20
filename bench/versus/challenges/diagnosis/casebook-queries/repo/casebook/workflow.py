"""Write operations for opening and maintaining case files.

Callers retain control of the transaction, so a workflow can compose these
operations atomically. Access grants are explicit; merely creating an activity
or attaching a document never changes who can see a case.
"""
from .access import can_view

STATUSES = ('open', 'pending', 'review', 'closed')


def _positive(value, name):
    if type(value) is not int or value <= 0:
        raise ValueError(f'{name} must be a positive integer')


def _text(value, name):
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f'{name} must be nonempty')


def create_case(db, case_id, title, status, priority, owner_id):
    _positive(case_id, 'case_id')
    _positive(owner_id, 'owner_id')
    _text(title, 'title')
    if status not in STATUSES:
        raise ValueError('unknown status')
    if type(priority) is not int or not 0 <= priority <= 4:
        raise ValueError('invalid priority')
    db.execute('INSERT INTO cases (id,title,status,priority,owner_id) VALUES (?,?,?,?,?)',
               (case_id, title, status, priority, owner_id))


def update_case(db, actor, case_id, *, title=None, status=None, priority=None):
    _positive(actor, 'actor')
    if not can_view(db, actor, case_id):
        raise PermissionError('case not visible')
    changes = []
    args = []
    if title is not None:
        _text(title, 'title')
        changes.append('title=?')
        args.append(title)
    if status is not None:
        if status not in STATUSES:
            raise ValueError('unknown status')
        changes.append('status=?')
        args.append(status)
    if priority is not None:
        if type(priority) is not int or not 0 <= priority <= 4:
            raise ValueError('invalid priority')
        changes.append('priority=?')
        args.append(priority)
    if changes:
        db.execute(f"UPDATE cases SET {', '.join(changes)} WHERE id=?", (*args, case_id))


def grant(db, actor, case_id, user):
    _positive(user, 'user')
    row = db.execute('SELECT owner_id FROM cases WHERE id=?', (case_id,)).fetchone()
    if row is None or row['owner_id'] != actor:
        raise PermissionError('only the owner may grant access')
    db.execute('INSERT OR IGNORE INTO case_access (case_id,user_id) VALUES (?,?)', (case_id, user))


def revoke(db, actor, case_id, user):
    row = db.execute('SELECT owner_id FROM cases WHERE id=?', (case_id,)).fetchone()
    if row is None or row['owner_id'] != actor:
        raise PermissionError('only the owner may revoke access')
    db.execute('DELETE FROM case_access WHERE case_id=? AND user_id=?', (case_id, user))


def add_contact(db, actor, case_id, contact_id, name, role):
    _positive(contact_id, 'contact_id')
    _text(name, 'name')
    _text(role, 'role')
    if not can_view(db, actor, case_id):
        raise PermissionError('case not visible')
    db.execute('INSERT INTO contacts (id,case_id,name,role) VALUES (?,?,?,?)',
               (contact_id, case_id, name, role))


def attach(db, actor, case_id, attachment_id, filename, media_type):
    _positive(attachment_id, 'attachment_id')
    _text(filename, 'filename')
    _text(media_type, 'media_type')
    if not can_view(db, actor, case_id):
        raise PermissionError('case not visible')
    db.execute('INSERT INTO attachments (id,case_id,filename,media_type) VALUES (?,?,?,?)',
               (attachment_id, case_id, filename, media_type))


def record_activity(db, actor, case_id, activity_id, kind, message):
    _positive(activity_id, 'activity_id')
    _text(kind, 'kind')
    _text(message, 'message')
    if not can_view(db, actor, case_id):
        raise PermissionError('case not visible')
    db.execute('INSERT INTO activities (id,case_id,kind,message) VALUES (?,?,?,?)',
               (activity_id, case_id, kind, message))
