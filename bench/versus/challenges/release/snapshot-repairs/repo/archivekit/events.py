"""Queries over immutable archive revisions."""
from copy import deepcopy
from .models import integer, name


def query(records, start, end, document=None):
    integer(start, 'start')
    integer(end, 'end')
    if end < start:
        raise ValueError('end before start')
    if document is not None:
        name(document)
    selected = [item for item in records
                if start <= item['time'] <= end
                and (document is None or item['id'] == document)]
    return deepcopy(sorted(selected, key=lambda item: (item['time'], item['id'], item['revision'])))
