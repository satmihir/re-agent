"""Booking coverage against expanded service."""
from .expand import expand


def available(schedule, start, end):
    return expand(schedule, start, end) == [(start, end)]
