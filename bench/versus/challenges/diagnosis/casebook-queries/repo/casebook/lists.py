"""Case-list view with access filtering and stable pagination."""
from .access import can_view


def list_cases(db, user, status=None, limit=50, offset=0):
    if not 0 <= limit <= 50 or offset < 0:
        raise ValueError('invalid page')
    rows = db.execute('SELECT id, title, status, priority, owner_id FROM cases ORDER BY id').fetchall()
    visible = []
    for row in rows:
        if status is not None and row['status'] != status:
            continue
        if can_view(db, user, row['id']):
            visible.append(dict(row))
    return visible[offset:offset + limit]
