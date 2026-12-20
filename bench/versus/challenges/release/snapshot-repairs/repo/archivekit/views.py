"""Derive the most recent revision of each document."""


def snapshot(records):
    current = {}
    for entry in records:
        key = entry['id']
        previous = current.get(key)
        if previous is None or entry['revision'] > previous['revision']:
            current[key] = entry
    return [dict(current[key]) for key in sorted(current)]


def by_id(records, key):
    for item in snapshot(records):
        if item['id'] == key:
            return item
    raise KeyError(key)
