"""Work queue sorted by urgency and least recent activity.

An inactive case has latest activity zero and sorts before active cases of
its priority. The user sees only open or pending cases. Child counts are
computed independently to avoid counting contacts as activity.
"""
from .access import can_view


def work_queue(db, user, limit=50, offset=0):
    if not 0 <= limit <= 50 or offset < 0:
        raise ValueError('invalid page')
    result = []
    for row in db.execute("SELECT id,title,priority FROM cases WHERE status IN ('open','pending') ORDER BY id"):
        if not can_view(db, user, row['id']):
            continue
        count, latest = db.execute('SELECT COUNT(*),MAX(id) FROM activities WHERE case_id=?',
                                   (row['id'],)).fetchone()
        result.append({'id': row['id'], 'title': row['title'], 'priority': row['priority'],
                       'activity_count': count, 'latest_id': latest or 0})
    result.sort(key=lambda item: (-item['priority'], item['latest_id'], item['id']))
    return result[offset:offset + limit]
