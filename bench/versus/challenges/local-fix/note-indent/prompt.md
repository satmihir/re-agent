Our plain-text report export is damaging the formatting of multiline notes. For example, a note with body `Steps:\n    restart worker\n    check queue` currently exports as:

```text
- Steps:
restart worker
check queue
```

It should instead export as:

```text
- Steps:
    restart worker
    check queue
```

Please fix the note formatting in the report exporter so that indentation inside the body survives. Keep the existing report layout and the behavior for ordinary single-line notes.
