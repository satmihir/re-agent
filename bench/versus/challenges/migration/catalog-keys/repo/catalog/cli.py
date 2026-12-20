"""Batch desk interface; outputs JSON to stdout."""
import argparse
import json
from .app import Catalog
from .jsonio import read_json
from .csvio import read_csv
from .orders import read_orders


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=['lookup', 'inventory', 'prices', 'reserve', 'partner', 'transfer', 'book'])
    parser.add_argument('catalog')
    parser.add_argument('--format', choices=['json', 'csv'], default='json')
    parser.add_argument('--id')
    parser.add_argument('--orders')
    parser.add_argument('--partner-file')
    parser.add_argument('--partner')
    parser.add_argument('--to')
    parser.add_argument('--quantity', type=int)
    parser.add_argument('--order-id')
    parser.add_argument('--snapshot-in')
    parser.add_argument('--snapshot-out')
    args = parser.parse_args()
    try:
        rows = (read_json if args.format == 'json' else read_csv)(args.catalog)
        catalog = Catalog(rows)
        if args.snapshot_in:
            catalog.merge(args.snapshot_in)
        if args.command == 'lookup':
            result = catalog.lookup(args.id)
        elif args.command == 'inventory':
            result = catalog.inventory()
        elif args.command == 'prices':
            result = catalog.price_list()
        elif args.command == 'partner':
            catalog.import_partner(args.partner_file)
            result = catalog.partner_inventory(args.partner)
        elif args.command == 'transfer':
            result = {'transfer': catalog.transfer(args.id, args.to, args.quantity),
                      'inventory': catalog.inventory(), 'audit': catalog.audit_log()}
        else:
            lines = read_orders(args.orders)
            allocations = catalog.book(args.order_id, lines) if args.command == 'book' else catalog.reserve(lines)
            result = {'allocations': allocations, 'inventory': catalog.inventory(), 'audit': catalog.audit_log()}
        if args.snapshot_out:
            catalog.save(args.snapshot_out)
    except (KeyError, ValueError, TypeError, OSError) as exc:
        parser.exit(2, f'error: {exc}\n')
    print(json.dumps(result, sort_keys=True))


if __name__ == '__main__':
    main()
