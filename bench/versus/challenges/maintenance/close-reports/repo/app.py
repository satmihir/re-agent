"""Command-line export for the payroll close."""
import json
import sys
from payroll.close import close_batch


def main():
    with open(sys.argv[1], encoding='utf-8') as batch_file:
        batch = json.load(batch_file)
    print(json.dumps(close_batch(batch), indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
