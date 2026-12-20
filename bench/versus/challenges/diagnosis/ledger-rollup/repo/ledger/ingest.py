"""Read the signed postings exported by the ledger."""
import csv
import gzip
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Posting:
    reference: str
    account: str
    currency: str
    amount: int


def read_postings(path):
    with gzip.open(Path(path), 'rt', newline='', encoding='utf-8') as stream:
        reader = csv.DictReader(stream)
        required = {'reference', 'account', 'currency', 'amount'}
        if not required.issubset(reader.fieldnames or []):
            raise ValueError(f'{path}: missing posting columns')
        for row in reader:
            account, currency = row['account'].strip(), row['currency'].strip()
            if not account or not currency:
                raise ValueError(f'{path}: empty account or currency')
            yield Posting(row['reference'], account, currency, int(row['amount']))
