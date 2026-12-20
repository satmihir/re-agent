"""The data collected for a shift report."""
from dataclasses import dataclass, field


@dataclass
class Note:
    body: str
    author: str = ""


@dataclass
class Report:
    title: str
    notes: list[Note] = field(default_factory=list)

    def add(self, body: str, author: str = "") -> None:
        self.notes.append(Note(body, author))
