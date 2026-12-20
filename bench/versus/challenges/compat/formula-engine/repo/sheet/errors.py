"""Errors are displayed as ordinary spreadsheet strings."""
ERRORS = {'#PARSE!', '#DIV/0!', '#VALUE!', '#NAME?', '#CYCLE!'}


def is_error(value):
    return isinstance(value, str) and value in ERRORS
