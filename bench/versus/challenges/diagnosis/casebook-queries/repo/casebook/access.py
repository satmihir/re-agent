"""Read-time access checks. Grants are deliberately not cached."""

def can_view(db, user, case_id):
    row = db.execute('''SELECT 1 FROM cases c WHERE c.id = ?
        AND (c.owner_id = ? OR EXISTS
            (SELECT 1 FROM case_access a WHERE a.case_id = c.id AND a.user_id = ?))''',
        (case_id, user, user)).fetchone()
    return row is not None


def unique_ids(case_ids):
    ids = list(dict.fromkeys(case_ids))
    if len(case_ids) > 100:
        raise ValueError('at most 100 case IDs')
    return ids
