"""JSON command line for stateless callers."""
import json
import sys
from . import snapshot
from .receiving import receive
from .reservations import reserve, release
from .allocation import allocate
from .adjustments import adjust
from .transfer import transfer
from .stocktake import stocktake
from .report import rows


def run(request):
    inventory = snapshot.load(request['snapshot'])
    action = request['action']
    if action == 'report':
        result = rows(inventory)
    elif action == 'transfer':
        result = transfer(inventory, request['warehouse'], request['destination'], request['sku'], request['quantity'])
    elif action == 'stocktake':
        result = stocktake(inventory, request['warehouse'], request['sku'], request['quantity'])
    else:
        functions = {'receive': receive, 'reserve': reserve, 'release': release,
                     'allocate': allocate, 'adjust': adjust}
        if action not in functions:
            raise ValueError('unknown action')
        result = functions[action](inventory, request['warehouse'], request['sku'], request['quantity'])
    return {'snapshot': snapshot.dump(inventory), 'result': result}


def main():
    try:
        print(json.dumps(run(json.load(sys.stdin)), sort_keys=True))
    except (ValueError, KeyError) as exc:
        print(str(exc), file=sys.stderr)
        raise SystemExit(2)


if __name__ == '__main__':
    main()
