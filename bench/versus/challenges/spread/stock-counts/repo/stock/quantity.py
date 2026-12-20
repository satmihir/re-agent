"""Validation at operation boundaries."""


def integer(value, *, zero=False, signed=False):
    if isinstance(value, bool):
        raise ValueError('quantity must be a whole number')
    if isinstance(value, str):
        if not value or value.strip() != value or not value.lstrip('-').isdigit():
            raise ValueError('quantity must be a whole number')
        value = int(value)
    if not isinstance(value, int):
        raise ValueError('quantity must be a whole number')
    if (not signed and value < 0) or (not zero and value == 0):
        raise ValueError('quantity out of range')
    return value
