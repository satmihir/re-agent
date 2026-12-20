"""Command-line interface for local archive operations."""
import argparse
import json
import sys
from .archive import Archive
from .bundle import export_bundle, import_bundle
from .jsonlines import read_jsonl, write_jsonl
from .store import FileStore


def parser():
    p = argparse.ArgumentParser(description='Local snapshot archive')
    p.add_argument('--store', required=True, help='checkpoint directory')
    sub = p.add_subparsers(dest='command', required=True)
    sub.add_parser('versions')
    sub.add_parser('snapshot')
    events = sub.add_parser('query')
    events.add_argument('--start', type=int, required=True)
    events.add_argument('--end', type=int, required=True)
    events.add_argument('--id')
    load = sub.add_parser('import-jsonl')
    load.add_argument('path')
    bundle = sub.add_parser('import-bundle')
    bundle.add_argument('path')
    output = sub.add_parser('export-jsonl')
    output.add_argument('path')
    output = sub.add_parser('export-bundle')
    output.add_argument('path')
    trim = sub.add_parser('compact')
    trim.add_argument('--keep', type=int, required=True)
    return p


def main(argv=None):
    args = parser().parse_args(argv)
    try:
        store = FileStore(args.store)
        if args.command == 'versions':
            result = store.versions()
        else:
            try:
                archive = store.load()
            except FileNotFoundError:
                archive = Archive()
            if args.command == 'snapshot':
                result = archive.snapshot()
            elif args.command == 'query':
                result = archive.query(args.start, args.end, args.id)
            elif args.command in ('import-jsonl', 'import-bundle'):
                entries = read_jsonl(args.path) if args.command == 'import-jsonl' else import_bundle(args.path)
                added = archive.merge(entries)
                result = {'added': added, 'version': store.save(archive)}
            elif args.command == 'compact':
                removed = archive.compact(args.keep)
                result = {'removed': removed, 'version': store.save(archive)}
            else:
                if args.command == 'export-jsonl':
                    write_jsonl(args.path, archive.records())
                else:
                    export_bundle(args.path, archive.records())
                result = {'count': len(archive.records())}
        print(json.dumps(result, ensure_ascii=False, sort_keys=True))
        return 0
    except (ValueError, KeyError, OSError) as exc:
        print(str(exc), file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
