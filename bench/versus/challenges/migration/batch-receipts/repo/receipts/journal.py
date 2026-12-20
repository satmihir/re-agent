"""In-memory batch-level audit trail."""
from copy import deepcopy


def append(events, summary):
    events.append({'accepted': summary['accepted'], 'gross_cents': summary['gross_cents']})


def read(events):
    return deepcopy(events)
