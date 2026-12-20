from textstats import word_count


def test_runs_of_spaces():
    assert word_count("hello   world") == 2


def test_tabs_and_newlines():
    assert word_count("one\ttwo\nthree  four ") == 4


def test_empty():
    assert word_count("") == 0
    assert word_count("   ") == 0
