import importlib
import json
import subprocess
import sys

import pytest

FORMATS = ('csv', 'tsv', 'markdown', 'html', 'xml', 'json', 'jsonl',
           'repr', 'yaml', 'sql', 'latex', 'ini', 'terminal', 'fixed')


def plugin(name):
    return importlib.import_module('reports.plugins.' + name)


@pytest.mark.parametrize('name', FORMATS)
@pytest.mark.parametrize('labels', [('', 'Long display label 123'), ('x|&"', 'é_%')])
def test_aliases_are_formatted_like_ordinary_names_without_changing_lookup(name, labels):
    columns = [{'key': 'internal_a', 'label': labels[0]},
               {'key': 'internal_b', 'label': labels[1]}, {'key': 'plain'}]
    rows = [{'internal_a': 'one|&', 'internal_b': 12, 'plain': 'yes', labels[0]: 'WRONG'},
            {'internal_a': 'two', 'plain': 'no'}]
    # Unaliased export is an oracle for each plugin's own established escaping,
    # width, and serialization rules, using transformed keys and values.
    display_columns = [{'key': labels[0]}, {'key': labels[1]}, {'key': 'plain'}]
    display_rows = [{labels[0]: row.get('internal_a', ''), labels[1]: row.get('internal_b', ''),
                     'plain': row.get('plain', '')} for row in rows]
    actual = plugin(name).render(columns, rows)
    expected = plugin(name).render(display_columns, display_rows)
    assert actual == expected
    assert 'WRONG' not in actual
    report = {'columns': columns, 'rows': rows}
    cli = subprocess.run([sys.executable, '-m', 'reports', name], input=json.dumps(report),
                         text=True, capture_output=True, check=True)
    assert cli.stdout == expected


@pytest.mark.parametrize('name', FORMATS)
def test_legacy_key_only_calls_and_empty_rows(name):
    render = plugin(name).render
    cols = [{'key': 'a'}, {'key': 'b'}]
    rows = [{'a': 'alpha', 'b': 'beta'}, {'a': 'gamma'}]
    assert render(cols, rows) == render([{'key': 'a', 'label': 'a'}, {'key': 'b', 'label': 'b'}], rows)
    assert render(cols, []) == render([{'key': 'a', 'label': 'a'}, {'key': 'b', 'label': 'b'}], [])


def test_json_value_types_missing_values_and_order():
    columns = [{'key': 'first', 'label': 'First'}, {'key': 'second', 'label': ''}, {'key': 'last'}]
    rows = [{'first': 3, 'second': None, 'last': False}, {'first': 0}]
    result = json.loads(plugin('json').render(columns, rows))
    assert result == [{'First': 3, '': None, 'last': False}, {'First': 0, '': '', 'last': ''}]
    assert list(result[0]) == ['First', '', 'last']
