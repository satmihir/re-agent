"""Checkpoint compatibility with the original account store."""
import json
from copy import deepcopy
from .state import State


def dumps(state):
    data = {'customers': state.customers, 'invoices': state.invoices}
    return json.dumps(data, sort_keys=True, separators=(',', ':'))


def loads(text):
    data = json.loads(text)
    if not isinstance(data, dict) or not isinstance(data.get('invoices'), dict):
        raise ValueError('invalid checkpoint')
    state = State(data.get('customers'))
    state.invoices = deepcopy(data['invoices'])
    return state
