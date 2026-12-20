import csv
import gzip
import io
import subprocess
import sys


def export(path, rows):
    with gzip.open(path, 'wt', encoding='utf-8', newline='') as f:
        writer = csv.writer(f)
        writer.writerow(['reference', 'account', 'currency', 'amount'])
        writer.writerows(rows)


def report(paths):
    result = subprocess.run([sys.executable, '-m', 'ledger.report', *map(str, paths)], capture_output=True, text=True, check=True)
    return {(r['account'], r['currency']): int(r['amount']) for r in csv.DictReader(io.StringIO(result.stdout))}


def test_report_is_invariant_to_file_partition_and_order(tmp_path):
    a, b, whole, empty = (tmp_path / (n + '.csv.gz') for n in ('a', 'b', 'whole', 'empty'))
    rows_a = [('one', 'clearing', 'USD', 100), ('dup', 'bank', 'EUR', -7), ('dup', 'bank', 'EUR', 2)]
    rows_b = [('two', 'clearing', 'USD', -125), ('three', 'clearing', 'EUR', 19), ('four', 'bank', 'EUR', 12)]
    for path, rows in [(a, rows_a), (b, rows_b), (whole, rows_a + rows_b), (empty, [])]:
        export(path, rows)
    expected = {('clearing', 'USD'): -25, ('clearing', 'EUR'): 19, ('bank', 'EUR'): 7}
    assert report([whole]) == expected
    assert report([a, empty, b]) == expected
    assert report([b, a]) == expected
