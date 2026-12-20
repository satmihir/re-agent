"""Public facade for the UI and batch reporting clients."""
from .lists import list_cases
from .contacts import contacts_for
from .attachments import attachments_for
from .feed import feed_for
from .facets import facets_for
from .metadata import metadata_for
from .queue import work_queue


class Casebook:
    def __init__(self, db, directory):
        self.db = db
        self.directory = directory

    def list(self, user, status=None, limit=50, offset=0):
        return list_cases(self.db, user, status, limit, offset)

    def contacts(self, user, ids):
        return contacts_for(self.db, user, ids)

    def attachments(self, user, ids):
        return attachments_for(self.db, user, ids)

    def feed(self, user, ids):
        return feed_for(self.db, user, ids)

    def facets(self, user):
        return facets_for(self.db, user)

    def queue(self, user, limit=50, offset=0):
        return work_queue(self.db, user, limit, offset)

    def metadata(self, user, ids):
        return metadata_for(self.db, self.directory, user, ids)
