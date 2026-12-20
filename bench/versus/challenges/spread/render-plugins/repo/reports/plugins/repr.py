"""Python literal export for local debugging."""


def render(columns, rows):
    records = [{c['key']: row.get(c['key'], '') for c in columns} for row in rows]
    return repr(records) + '\n'
