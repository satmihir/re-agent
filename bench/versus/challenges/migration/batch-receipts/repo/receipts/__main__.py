"""Run a batch against a local checkpoint."""
import argparse
from pathlib import Path
from . import csvio, jsonio, export_csv, export_json
from .service import Service


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=['import'])
    parser.add_argument('--state', required=True)
    parser.add_argument('--input', required=True)
    parser.add_argument('--input-format', choices=['csv', 'json'], required=True)
    parser.add_argument('--output', required=True)
    parser.add_argument('--output-format', choices=['csv', 'json'], required=True)
    args = parser.parse_args()
    service = Service.load(Path(args.state).read_text(encoding='utf-8'))
    text = Path(args.input).read_text(encoding='utf-8')
    rows = (csvio.read if args.input_format == 'csv' else jsonio.read)(text)
    result = service.ingest(rows)
    Path(args.state).write_text(service.dump(), encoding='utf-8')
    text = (export_csv.render if args.output_format == 'csv' else export_json.render)(result)
    Path(args.output).write_text(text, encoding='utf-8')


if __name__ == '__main__':
    main()
