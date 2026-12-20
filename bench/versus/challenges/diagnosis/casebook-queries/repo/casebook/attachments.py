"""Attachment summaries; content itself lives outside Casebook."""
from .access import can_view, unique_ids


def attachments_for(db, user, case_ids):
    result = {}
    for case_id in unique_ids(case_ids):
        if not can_view(db, user, case_id):
            continue
        rows = db.execute('SELECT id, filename, media_type FROM attachments WHERE case_id = ? ORDER BY id', (case_id,))
        result[case_id] = [dict(row) for row in rows]
    return result
