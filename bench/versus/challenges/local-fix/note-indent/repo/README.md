# Shift notes

Shift notes collects short handover reports and exports them as plain text.

```python
from notes import Report, render_report
report = Report("Morning")
report.add("Queue is clear", author="Sam")
print(render_report(report))
```

The text renderer uses a title, an underline and one bullet per note. Pasted note text is cleaned at its outer edges. Authors, if supplied, appear in parentheses after the body.
