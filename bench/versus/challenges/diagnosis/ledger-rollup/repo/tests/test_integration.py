"""Exercise compressed partition exports and compare with the source postings."""
import csv
import gzip
import io
import random
import subprocess
import sys

import pytest

from ledger.aggregate import rollup
from ledger.report import write_report


@pytest.mark.parametrize('parts', [2, 4])
@pytest.mark.parametrize('account_count', [20, 180])
@pytest.mark.parametrize('currencies', [('USD',), ('USD', 'EUR', 'GBP')], ids=['one-currency', 'multi-currency'])
@pytest.mark.parametrize('rows_per_part', [9000, 27000], ids=['small', 'large'])
def test_partitioned_close_reconciles(tmp_path, parts, account_count, currencies, rows_per_part):
    rng = random.Random(parts + account_count + len(currencies) + rows_per_part)
    paths = [tmp_path / f'part-{n}.csv.gz' for n in range(parts)]
    expected = {}
    # A synthetic close: multiple merchants, currencies and signed postings,
    # distributed by posting ID, with a bounded number of accounts.
    for part, path in enumerate(paths):
        with gzip.open(path, 'wt', newline='', encoding='utf-8', compresslevel=6) as out:
            writer = csv.writer(out)
            writer.writerow(['reference', 'account', 'currency', 'amount'])
            for row in range(rows_per_part):
                account = f'merchant-{rng.randrange(account_count):03d}'
                currency = rng.choice(currencies)
                amount = rng.randrange(-50000, 50001)
                writer.writerow([f'{part}-{row}', account, currency, amount])
                key = (account, currency)
                expected[key] = expected.get(key, 0) + amount
    actual = rollup(paths)
    assert actual == expected
    output = io.StringIO(newline='')
    write_report(actual, output)
    parsed = list(csv.DictReader(io.StringIO(output.getvalue())))
    assert {(r['account'], r['currency']): int(r['amount']) for r in parsed} == expected


def test_command_emits_csv_for_empty_export():
    result = subprocess.run([sys.executable, '-m', 'ledger.report'], check=True, capture_output=True, text=True)
    assert result.stdout == 'account,currency,amount\n'
