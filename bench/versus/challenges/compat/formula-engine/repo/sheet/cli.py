"""Calculate a JSON workbook from a file."""
import json
import sys
from .workbook import Workbook


def main(args):
    if len(args) != 1:
        raise ValueError('usage: python -m sheet.cli FILE')
    with open(args[0], encoding='utf8') as stream:
        data = json.load(stream)
    if not isinstance(data, dict):
        raise ValueError('workbook must be a JSON object')
    workbook = Workbook()
    for address, value in data.items():
        workbook.set(address, value)
    return {address: workbook.get(address) for address in data}


if __name__ == '__main__':
    try:
        print(json.dumps(main(sys.argv[1:])))
    except (OSError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        sys.exit(1)
