import json
import sys
from . import departures

if len(sys.argv) != 3:
    raise SystemExit('usage: python -m timetable OPERATOR YYYY-MM-DD')
print(json.dumps(departures(sys.argv[1], sys.argv[2]), indent=2))
