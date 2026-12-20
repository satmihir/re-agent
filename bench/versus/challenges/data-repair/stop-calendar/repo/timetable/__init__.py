"""Lookup departures from local operator exports."""
from datetime import date
from pathlib import Path
import json

FEEDS = Path(__file__).resolve().parent.parent / 'feeds'


def departures(operator, day, root=FEEDS):
    when = date.fromisoformat(day) if isinstance(day, str) else day
    result = []
    for path in sorted(Path(root).glob('*.json')):
        feed = json.loads(path.read_text(encoding='utf-8'))
        if feed['operator'].casefold() != operator.casefold():
            continue
        for route in feed['routes']:
            service = feed['services'][route['service']]
            active = service['start'] <= when.isoformat() <= service['end'] and when.weekday() in service['weekdays']
            exception = service.get('exceptions', {}).get(when.isoformat())
            if exception is not None:
                active = exception == 1
            if active:
                result.append({'route': route['route'], 'service': route['service'],
                               'time': route['time'], 'description': route['description']})
    return sorted(result, key=lambda r: (r['time'], r['route']))
