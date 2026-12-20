"""Retention planning for checkpoint archives."""
from collections import defaultdict
from copy import deepcopy
from .models import integer


def compact(records, keep):
    """Retain the newest `keep` revisions of each document in input order."""
    integer(keep, 'keep', 1)
    groups = defaultdict(list)
    for index, item in enumerate(records):
        groups[item['id']].append((index, item))
    selected = set()
    for group in groups.values():
        newest = sorted(group, key=lambda pair: pair[1]['time'], reverse=True)
        selected.update(index for index, _ in newest[:keep])
    return deepcopy([item for index, item in enumerate(records) if index in selected])
