import argparse
import sys

from .reader import parse_chunks
from .store import ContactStore
from .writer import write_cards


def main(argv=None):
    parser = argparse.ArgumentParser(description='Import and export contact snapshots')
    commands = parser.add_subparsers(dest='command', required=True)
    ingest = commands.add_parser('import')
    ingest.add_argument('state')
    ingest.add_argument('input')
    export = commands.add_parser('export')
    export.add_argument('state')
    export.add_argument('output')
    args = parser.parse_args(argv)
    try:
        store = ContactStore.load(args.state)
        if args.command == 'import':
            with open(args.input, 'rb') as src:
                result = parse_chunks(iter(lambda: src.read(4096), b''))
            if result.errors:
                for error in result.errors:
                    print(error, file=sys.stderr)
                return 1
            changed = store.merge(result.cards)
            store.save(args.state)
            print(f'{len(result.cards)} cards, {changed} changed, {len(result.errors)} errors')
            for error in result.errors:
                print(error, file=sys.stderr)
            return 1 if result.errors else 0
        with open(args.output, 'wb') as dest:
            dest.write(write_cards(store.active()))
        return 0
    except (OSError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
