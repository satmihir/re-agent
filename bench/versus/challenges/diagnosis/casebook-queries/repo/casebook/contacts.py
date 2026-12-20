"""Contact cards for the case overview."""
from .access import can_view, unique_ids


def contacts_for(db, user, case_ids):
    result = {}
    for case_id in unique_ids(case_ids):
        if not can_view(db, user, case_id):
            continue
        rows = db.execute('SELECT id, name, role FROM contacts WHERE case_id = ? ORDER BY id', (case_id,))
        result[case_id] = [dict(row) for row in rows]
    return result
