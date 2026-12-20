"""Render one day's schedule: python -m scheduler schedule.json YYYY-MM-DD."""
import json
import sys
from .snapshot import loads
from .reporting import daily


def main():
    with open(sys.argv[1], encoding='utf-8') as source:
        schedule = loads(source.read())
    print(json.dumps(daily(schedule, sys.argv[2]), sort_keys=True))


if __name__ == '__main__':
    main()
