"""Render a report supplied as JSON on standard input.

Example: python -m reports markdown < report.json
"""
import importlib
import json
import sys

FORMATS = ('csv', 'tsv', 'markdown', 'html', 'xml', 'json', 'jsonl',
           'repr', 'yaml', 'sql', 'latex', 'ini', 'terminal', 'fixed')


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in FORMATS:
        raise SystemExit('usage: python -m reports {' + ','.join(FORMATS) + '}')
    report = json.load(sys.stdin)
    plugin = importlib.import_module('reports.plugins.' + sys.argv[1])
    print(plugin.render(report['columns'], report['rows']), end='')


if __name__ == '__main__':
    main()
