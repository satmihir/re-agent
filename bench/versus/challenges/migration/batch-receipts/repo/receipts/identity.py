"""Identifiers used in the original batch feed."""


def valid_id(value):
    return isinstance(value, str) and bool(value)
