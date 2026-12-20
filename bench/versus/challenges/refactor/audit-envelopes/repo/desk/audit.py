"""Audit sink supporting legacy callers during the rollout."""
from copy import deepcopy


class MemorySink:
    def __init__(self):
        self.events = []

    def emit(self, action, *, actor, subject, details):
        self.events.append(deepcopy({'action': action, 'actor': actor,
                                     'subject': subject, 'details': details}))

    def record(self, actor_id, action, target, details):
        kind, separator, object_id = target.partition(':')
        if not separator:
            raise ValueError('target must contain a type')
        self.emit(action, actor={'kind': 'user', 'id': actor_id},
                  subject={'type': kind, 'id': object_id}, details=details)
