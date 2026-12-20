"""Read the formats used by booking desk and integrations."""
import csv
import json
from .model import Shipment


def from_dict(row):
    return Shipment(reference=row['reference'], zone=row['zone'],
                    weight_kg=row['weight_kg'], express=row.get('express', False))


def load_json(path):
    with open(path, encoding='utf-8') as stream:
        return [from_dict(row) for row in json.load(stream)]


def load_csv(path):
    with open(path, newline='', encoding='utf-8') as stream:
        rows = csv.DictReader(stream)
        result = []
        for row in rows:
            flag = row.get('express', '').strip().lower()
            if flag not in ('', 'true', 'false'):
                raise ValueError('invalid express')
            result.append(from_dict({**row, 'weight_kg': int(row['weight_kg']),
                                     'express': flag == 'true'}))
        return result
