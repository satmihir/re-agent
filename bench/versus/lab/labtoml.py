"""TOML for the lab's own small files, on Python 3.10 (no tomllib).

Uses tomllib when it is there. Otherwise reads the subset the lab writes and seats need: comments,
[tables], key = value with basic and literal strings (multi-line ones too), integers, floats,
booleans and one-line arrays of those.
"""

import re

try:
    import tomllib
except ImportError:  # Python 3.10
    tomllib = None


class TomlError(ValueError):
    pass


ESCAPES = {"n": "\n", "t": "\t", "r": "\r", '"': '"', "\\": "\\", "b": "\b", "f": "\f"}
KEY = re.compile(r'\s*([A-Za-z0-9_-]+|"[^"]*")\s*=\s*')


def loads(text):
    if tomllib is not None:
        try:
            return tomllib.loads(text)
        except tomllib.TOMLDecodeError as exc:
            raise TomlError(str(exc)) from exc
    return Parser(text).parse()


def load_file(path):
    with open(path, encoding="utf-8") as f:
        return loads(f.read())


class Parser:
    def __init__(self, text):
        self.s, self.i, self.line = text, 0, 1

    def fail(self, message):
        raise TomlError(f"line {self.s.count(chr(10), 0, self.i) + 1}: {message}")

    def parse(self):
        root = table = {}
        while self.i < len(self.s):
            self.skip_blank_and_comments()
            if self.i >= len(self.s):
                break
            if self.s[self.i] == "[":
                end = self.s.find("]", self.i)
                if end < 0 or self.s.startswith("[[", self.i):
                    self.fail("only [table] headers are supported")
                table = root
                for part in self.s[self.i + 1:end].strip().split("."):
                    table = table.setdefault(part.strip().strip('"'), {})
                    if not isinstance(table, dict):
                        self.fail(f"{part} is not a table")
                self.i = end + 1
                self.end_of_line()
                continue
            match = KEY.match(self.s, self.i)
            if not match:
                self.fail("expected key = value")
            key = match.group(1).strip('"')
            self.i = match.end()
            if key in table:
                self.fail(f"duplicate key {key}")
            table[key] = self.value()
            self.end_of_line()
        return root

    def skip_blank_and_comments(self):
        while self.i < len(self.s):
            c = self.s[self.i]
            if c in " \t\r\n":
                self.i += 1
            elif c == "#":
                end = self.s.find("\n", self.i)
                self.i = len(self.s) if end < 0 else end
            else:
                break

    def end_of_line(self):
        while self.i < len(self.s) and self.s[self.i] in " \t\r":
            self.i += 1
        if self.i < len(self.s) and self.s[self.i] == "#":
            end = self.s.find("\n", self.i)
            self.i = len(self.s) if end < 0 else end
        if self.i < len(self.s) and self.s[self.i] != "\n":
            self.fail("unexpected text after value")

    def value(self):
        s, i = self.s, self.i
        if s.startswith('"""', i) or s.startswith("'''", i):
            quote = s[i:i + 3]
            end = s.find(quote, i + 3)
            if end < 0:
                self.fail("unterminated multi-line string")
            while s.startswith(quote[0], end + 3):  # up to two quotes may end the content
                end += 1
            body = s[i + 3:end]
            if body.startswith("\n"):
                body = body[1:]
            elif body.startswith("\r\n"):
                body = body[2:]
            self.i = end + 3
            return self.unescape(body, multiline=True) if quote == '"""' else body
        if s.startswith('"', i):
            j = i + 1
            while j < len(s) and s[j] != '"':
                if s[j] == "\n":
                    self.fail("newline in string")
                j += 2 if s[j] == "\\" else 1
            if j >= len(s):
                self.fail("unterminated string")
            self.i = j + 1
            return self.unescape(s[i + 1:j])
        if s.startswith("'", i):
            end = s.find("'", i + 1)
            if end < 0 or "\n" in s[i + 1:end]:
                self.fail("unterminated string")
            self.i = end + 1
            return s[i + 1:end]
        if s.startswith("[", i):
            self.i += 1
            items = []
            while True:
                self.skip_blank_and_comments()
                if self.s.startswith("]", self.i):
                    self.i += 1
                    return items
                items.append(self.value())
                self.skip_blank_and_comments()
                if self.s.startswith(",", self.i):
                    self.i += 1
                elif not self.s.startswith("]", self.i):
                    self.fail("expected , or ] in array")
        match = re.compile(r"[^\s,\]#]+").match(s, i)
        if not match:
            self.fail("expected a value")
        word = match.group(0)
        self.i = match.end()
        if word in ("true", "false"):
            return word == "true"
        try:
            return int(word.replace("_", ""), 0) if re.fullmatch(r"[+-]?(0x[0-9a-fA-F_]+|[0-9_]+)", word) \
                else float(word.replace("_", ""))
        except ValueError:
            self.fail(f"cannot read value {word!r}")

    def unescape(self, body, multiline=False):
        out, j = [], 0
        while j < len(body):
            c = body[j]
            if c != "\\":
                out.append(c)
                j += 1
                continue
            n = body[j + 1] if j + 1 < len(body) else ""
            if n in ESCAPES:
                out.append(ESCAPES[n])
                j += 2
            elif n in ("u", "U"):
                width = 4 if n == "u" else 8
                out.append(chr(int(body[j + 2:j + 2 + width], 16)))
                j += 2 + width
            elif multiline and n in " \t\r\n":
                j += 1
                while j < len(body) and body[j] in " \t\r\n":
                    j += 1
            else:
                self.fail(f"bad escape \\{n}")
        return "".join(out)
