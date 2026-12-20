"""Quote a single settlement using the maintained schedule."""
import argparse
import json
from datetime import date
from pathlib import Path


def load_schedule():
    with (Path(__file__).parent / 'rates.json').open(encoding='utf-8') as source:
        return json.load(source)


def fee(region, account, day, monthly_cents, transaction_cents):
    day = date.fromisoformat(day) if isinstance(day, str) else day
    if not isinstance(day, date):
        raise ValueError('invalid date')
    if any(type(x) is not int or x < 0 for x in (monthly_cents, transaction_cents)):
        raise ValueError('amounts must be nonnegative integer cents')
    entries = load_schedule()['regions']
    try:
        plan = next(item for item in entries if item['region'] == region)['accounts'][account]
    except (StopIteration, KeyError):
        raise ValueError('unknown region or account') from None
    eligible = [v for v in plan['versions'] if date.fromisoformat(v['from']) <= day]
    if not eligible:
        raise ValueError('no schedule for date')
    version = max(eligible, key=lambda v: v['from'])
    band = max((b for b in version['bands'] if b['start'] <= monthly_cents), key=lambda b: b['start'])
    return (transaction_cents * band['bps'] + 5000) // 10000


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('region')
    parser.add_argument('account')
    parser.add_argument('date')
    parser.add_argument('monthly_cents', type=int)
    parser.add_argument('transaction_cents', type=int)
    args = parser.parse_args()
    print(fee(args.region, args.account, args.date, args.monthly_cents, args.transaction_cents))


if __name__ == '__main__':
    main()
