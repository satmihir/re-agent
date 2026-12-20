"""Read machine-generated batch data."""
import json


def read(text):
    data = json.loads(text)
    if not isinstance(data, list):
        raise ValueError('expected JSON array')
    return data
