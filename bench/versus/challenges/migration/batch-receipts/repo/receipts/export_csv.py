"""Legacy CSV export of one batch summary."""
import csv
import io


def render(summary):
    output = io.StringIO(newline='')
    writer = csv.DictWriter(output, fieldnames=('accepted', 'gross_cents'), lineterminator='\n')
    writer.writeheader()
    writer.writerow(summary)
    return output.getvalue()
