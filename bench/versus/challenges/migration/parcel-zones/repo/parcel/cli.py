"""Command line booking desk interface."""
import argparse
import json
from .ingest import load_json, load_csv
from .batch import quote_batch
from .manifest import manifest


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=['quote', 'manifest'])
    parser.add_argument('path')
    parser.add_argument('--format', choices=['json', 'csv'], default='json')
    args = parser.parse_args()
    try:
        shipments = (load_json if args.format == 'json' else load_csv)(args.path)
        result = quote_batch(shipments) if args.command == 'quote' else manifest(shipments)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        parser.exit(2, f'error: {exc}\n')
    print(json.dumps(result, sort_keys=True))


if __name__ == '__main__':
    main()
