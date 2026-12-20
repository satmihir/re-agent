"""Combine per-partition totals into a close report."""
from collections import defaultdict
from .ingest import read_postings


def partition_totals(postings):
    totals = defaultdict(int)
    for posting in postings:
        totals[(posting.account, posting.currency)] += posting.amount
    return dict(totals)


def rollup(paths):
    totals = {}
    for path in paths:
        part = partition_totals(read_postings(path))
        totals.update(part)
    return totals
