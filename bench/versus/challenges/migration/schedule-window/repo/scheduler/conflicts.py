"""Detect booking collisions."""
from .clock import moment


def conflicts(bookings):
    result = []
    for i, a in enumerate(bookings):
        for b in bookings[i + 1:]:
            if moment(a['start']) < moment(b['end']) and moment(b['start']) < moment(a['end']):
                result.append(tuple(sorted((a['id'], b['id']))))
    return sorted(result)
