import argparse
import json
import sys

from .archive import create_archive


def main(argv=None):
    parser = argparse.ArgumentParser(description='Create a ZIP snapshot of a directory')
    parser.add_argument('source')
    parser.add_argument('destination')
    args = parser.parse_args(argv)
    try:
        report = create_archive(args.source, args.destination)
    except (OSError, ValueError) as exc:
        print(f'archive: {exc}', file=sys.stderr)
        return 1
    print(json.dumps(report))
    return 0


if __name__ == '__main__':
    sys.exit(main())
