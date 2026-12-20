from textstats import average_word_length, word_count


def test_word_count_simple():
    assert word_count("one two three") == 3


def test_average_word_length():
    assert average_word_length("ab abcd") == 3.0
