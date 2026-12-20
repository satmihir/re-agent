"""INSERT statements for importing reports into a staging table."""


def identifier(value):
    return '"' + str(value).replace('"', '""') + '"'


def literal(value):
    return "'" + str(value).replace("'", "''") + "'"


def render(columns, rows):
    names = ', '.join(identifier(c['key']) for c in columns)
    return ''.join('INSERT INTO report (' + names + ') VALUES (' + ', '.join(literal(row.get(c['key'], '')) for c in columns) + ');\n' for row in rows)
