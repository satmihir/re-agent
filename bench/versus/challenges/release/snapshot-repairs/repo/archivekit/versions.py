"""Version allocation for a directory of numbered checkpoints."""
import re

_PATTERN = re.compile(r'^checkpoint-([1-9][0-9]*)[.]json$')


def sequence(filename):
    match = _PATTERN.fullmatch(filename)
    if match is None:
        return None
    return int(match.group(1))


def filename(number):
    if type(number) is not int or number < 1:
        raise ValueError('invalid checkpoint number')
    return f'checkpoint-{number}.json'


def list_versions(names):
    pairs = [(str(sequence(n)), n) for n in names if sequence(n) is not None]
    return [int(number) for number, _ in sorted(pairs)]


def next_version(names):
    versions = list_versions(names)
    return versions[-1] + 1 if versions else 1
