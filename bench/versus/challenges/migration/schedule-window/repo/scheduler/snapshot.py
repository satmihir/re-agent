"""Persist schedules as portable JSON."""
import json
from .normalize import normalize


def loads(text):
    return normalize(json.loads(text))


def dumps(schedule):
    return json.dumps(normalize(schedule), sort_keys=True, separators=(',', ':'))
