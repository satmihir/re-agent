from notes import Note, Report, render_report
from notes.export import render_note


def test_multiline_indentation():
    assert render_note(Note("Steps:\n    restart worker\n    check queue")) == (
        "- Steps:\n    restart worker\n    check queue"
    )


def test_nested_and_blank_lines_and_author():
    note = Note(" First  \n\tchild\n\n      grandchild  \nlast ", "Mina")
    assert render_note(note) == "- First  \n\tchild\n\n      grandchild  \nlast (Mina)"


def test_report_keeps_notes_separate():
    report = Report("A", [Note("Head\n  child"), Note(" x ", "Jo")])
    assert render_report(report) == "A\n=\n\n- Head\n  child\n- x (Jo)\n"


def test_single_line_compatibility():
    assert render_note(Note("  single line  ")) == "- single line"
    assert render_note(Note("   ", "A")) == "-  (A)"
    assert render_note(Note("")) == "- "
