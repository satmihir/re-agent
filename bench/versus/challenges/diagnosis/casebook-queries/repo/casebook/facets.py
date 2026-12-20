"""Counts for the sidebar over the full accessible population."""
from .access import can_view


def facets_for(db, user):
    statuses, priorities = {}, {}
    for row in db.execute('SELECT id, status, priority FROM cases ORDER BY id'):
        if can_view(db, user, row['id']):
            statuses[row['status']] = statuses.get(row['status'], 0) + 1
            priorities[row['priority']] = priorities.get(row['priority'], 0) + 1
    return {'status': statuses, 'priority': priorities}
