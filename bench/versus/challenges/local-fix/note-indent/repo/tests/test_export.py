from notes import Note, Report, render_report
from notes.export import render_note


def test_report_layout():
    report = Report("Handover")
    report.add("  Queue is clear  ", "Sam")
    report.add("Follow up tomorrow")
    assert render_report(report) == (
        "Handover\n========\n\n- Queue is clear (Sam)\n- Follow up tomorrow\n"
    )


def test_empty_report_and_note():
    assert render_report(Report("Shift")) == "Shift\n=====\n\n"
    assert render_note(Note("")) == "- "
