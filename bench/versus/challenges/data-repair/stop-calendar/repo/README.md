# Winter journey lookup

Each operator publishes an independent JSON feed under `feeds/`. Routes link departure patterns to service IDs. Services specify a date range and weekdays (Monday=0), with dated exceptions: `1` adds service and `2` removes it, overriding the weekly pattern. Service IDs are scoped to their feed. Extra and school routes can share corridors with the regular service but are separate departure patterns.

Run `python -m timetable Alder 2026-12-24` for departures; use `python -m pytest -q` for tests. The query API `departures(operator, day, root=...)` returns dictionaries containing route, service, time and description. `root` can point at another feeds directory for testing imports.
