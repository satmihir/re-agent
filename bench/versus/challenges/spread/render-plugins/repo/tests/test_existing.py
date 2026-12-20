import importlib
import json
import subprocess
import sys

from reports.__main__ import FORMATS


def test_csv_and_json_existing_exports():
    from reports.plugins import csv, json as json_plugin
    columns = [{'key': 'sku'}, {'key': 'qty'}]
    rows = [{'sku': 'A,1', 'qty': 2}, {'sku': 'B'}]
    assert csv.render(columns, rows) == 'sku,qty\n"A,1",2\nB,\n'
    assert json.loads(json_plugin.render(columns, rows)) == [{'sku': 'A,1', 'qty': 2}, {'sku': 'B', 'qty': ''}]


def test_all_plugins_work_through_cli():
    report = {'columns': [{'key': 'name'}], 'rows': [{'name': 'Ada'}]}
    for name in FORMATS:
        expected = importlib.import_module('reports.plugins.' + name).render(**report)
        result = subprocess.run([sys.executable, '-m', 'reports', name], input=json.dumps(report), text=True, capture_output=True, check=True)
        assert result.stdout == expected
        assert 'Ada' in result.stdout
