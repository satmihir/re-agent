"""Legacy JSON export of one batch summary."""
import json


def render(summary):
    return json.dumps(summary, sort_keys=True, separators=(',', ':')) + '\n'
