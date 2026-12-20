"""CSV close report command."""
import argparse
import csv
import sys
from .aggregate import rollup


def write_report(totals, output):
    writer = csv.writer(output, lineterminator='\n')
    writer.writerow(['account', 'currency', 'amount'])
    for (account, currency), amount in sorted(totals.items()):
        writer.writerow([account, currency, amount])


def main(argv=None):
    parser = argparse.ArgumentParser(description='Create a ledger close report')
    parser.add_argument('partitions', nargs='*', help='gzip CSV exports')
    args = parser.parse_args(argv)
    write_report(rollup(args.partitions), sys.stdout)


if __name__ == '__main__':
    main()
