"""Create a deterministic, varied office for local profiling and integration tests."""
from .directory import MetadataDirectory
from .schema import connect, create


def office(count=1200):
    db = connect()
    create(db)
    cases, grants, contacts, attachments, activities = [], [], [], [], []
    references = {}
    statuses = ('open', 'pending', 'closed', 'review')
    for i in range(1, count + 1):
        owner = (i % 11) + 1
        cases.append((i, f'Case {i:05d}', statuses[i % 4], i % 5, owner))
        if i % 3 == 0:
            grants.append((i, 1))
        if i % 7 == 0 and owner != 2:
            grants.append((i, 2))
        for j in range(i % 4):
            contacts.append((i * 10 + j, i, f'Person {i}-{j}', ('client', 'advocate', 'witness')[j % 3]))
        for j in range(i % 3):
            attachments.append((i * 10 + j, i, f'document-{i}-{j}.pdf', 'application/pdf'))
        for j in range(i % 5):
            activities.append((i * 10 + j, i, ('note', 'call', 'review')[j % 3], f'Activity {i}-{j}'))
        if i % 4:
            references[i] = f'EXT-{i:05d}'
    db.executemany('INSERT INTO cases VALUES (?,?,?,?,?)', cases)
    db.executemany('INSERT INTO case_access VALUES (?,?)', grants)
    db.executemany('INSERT INTO contacts VALUES (?,?,?,?)', contacts)
    db.executemany('INSERT INTO attachments VALUES (?,?,?,?)', attachments)
    db.executemany('INSERT INTO activities VALUES (?,?,?,?)', activities)
    db.commit()
    return db, MetadataDirectory(references)
