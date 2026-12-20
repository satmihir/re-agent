"""Resolve current external references for visible cases."""
from .access import can_view, unique_ids


def metadata_for(db, directory, user, case_ids):
    result = {}
    for case_id in unique_ids(case_ids):
        if can_view(db, user, case_id):
            result[case_id] = directory.get(case_id)
    return result
