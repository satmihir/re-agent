"""Recent activity rollup for case cards."""
from .access import can_view, unique_ids


def feed_for(db, user, case_ids):
    result = {}
    for case_id in unique_ids(case_ids):
        if not can_view(db, user, case_id):
            continue
        count = db.execute('SELECT COUNT(*) FROM activities WHERE case_id = ?', (case_id,)).fetchone()[0]
        row = db.execute('SELECT id, kind, message FROM activities WHERE case_id = ? ORDER BY id DESC LIMIT 1', (case_id,)).fetchone()
        result[case_id] = {'count': count, 'latest': dict(row) if row else None}
    return result
