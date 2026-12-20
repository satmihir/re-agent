"""Parsing helpers for local civil time."""
from datetime import datetime


def moment(value):
    return datetime.strptime(value, '%Y-%m-%dT%H:%M')


def clock(value):
    return datetime.strptime(value, '%H:%M').time()


def stamp(value):
    return value.strftime('%Y-%m-%dT%H:%M')
