"""Render a shift report as plain text."""
from .model import Note, Report


def render_note(note: Note) -> str:
    # Clean up pasted text before adding the list marker.
    body = "\n".join(line.strip() for line in note.body.split("\n"))
    suffix = f" ({note.author})" if note.author else ""
    return f"- {body}{suffix}"


def render_report(report: Report) -> str:
    lines = [report.title, "=" * len(report.title), ""]
    lines.extend(render_note(note) for note in report.notes)
    return "\n".join(lines) + "\n"
