import csv
import gzip

import pytest

from ledger.ingest import read_postings
from ledger.aggregate import partition_totals


def test_partition_preserves_signed_minor_units_and_currencies(tmp_path):
    path = tmp_path / 'export.csv.gz'
    with gzip.open(path, 'wt', encoding='utf-8', newline='') as f:
        writer = csv.writer(f)
        writer.writerow(['reference', 'account', 'currency', 'amount'])
        writer.writerows([['r1', 'a', 'USD', 123], ['r2', 'a', 'USD', -23], ['r3', 'a', 'EUR', 5]])
    assert partition_totals(read_postings(path)) == {('a', 'USD'): 100, ('a', 'EUR'): 5}


def test_missing_columns_are_rejected(tmp_path):
    path = tmp_path / 'bad.csv.gz'
    with gzip.open(path, 'wt', encoding='utf-8') as f:
        f.write('account,amount\na,1\n')
    with pytest.raises(ValueError, match='missing'):
        list(read_postings(path))
