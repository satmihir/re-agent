"""Canonical service regions and accepted customer spellings."""
ALIASES = {
    'domestic': 'domestic', 'home': 'domestic',
    'north': 'north', 'n': 'north',
    'south': 'south', 's': 'south',
}


def normalize(value):
    if not isinstance(value, str):
        raise ValueError('invalid zone')
    try:
        return ALIASES[value.strip().lower()]
    except KeyError:
        raise ValueError('unknown zone: ' + value) from None
