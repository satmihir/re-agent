# Service hours

The service desk stores local weekly opening hours as JSON. Run `python -m scheduler schedule.json 2025-01-06` to print a day's available minutes and intervals. The `scheduler` package supplies expansion, booking coverage, conflict checking and portable snapshots. Times are local civil times, not UTC. Run the regression suite with `python -m unittest discover -s tests -v`.

Example legacy schedule:

```json
{"weekly":{"mon":{"open":"09:00","close":"17:00"},"tue":{"open":"10:00","close":"12:30"}}}
```
