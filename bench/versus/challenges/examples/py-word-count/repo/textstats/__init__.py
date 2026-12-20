"""Small statistics about text."""


def word_count(text):
    """The number of words in text, separated by whitespace."""
    return len(text.split(" "))


def average_word_length(text):
    """The mean length of the words in text, or 0.0 for no words."""
    words = text.split()
    return sum(len(w) for w in words) / len(words) if words else 0.0
