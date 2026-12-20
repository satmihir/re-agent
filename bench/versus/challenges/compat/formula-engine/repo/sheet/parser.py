"""Recursive-descent parser. Nodes are simple tuples."""
from .lexer import tokenize


class Parser:
    def __init__(self, text):
        self.tokens = tokenize(text)
        self.pos = 0

    def peek(self):
        return self.tokens[self.pos][1]

    def take(self, text=None):
        token = self.tokens[self.pos]
        if text is not None and token[1] != text:
            raise ValueError('expected ' + text)
        self.pos += 1
        return token

    def parse(self):
        node = self.comparison()
        if self.tokens[self.pos][0] != 'eof':
            raise ValueError('unexpected token')
        return node

    def comparison(self):
        node = self.add()
        if self.peek() in ('=', '<>', '<', '<=', '>', '>='):
            op = self.take()[1]
            node = ('binary', op, node, self.add())
        return node

    def add(self):
        node = self.multiply()
        if self.peek() in ('+', '-'):
            op = self.take()[1]
            node = ('binary', op, node, self.add())
        return node

    def multiply(self):
        node = self.unary()
        if self.peek() in ('*', '/'):
            op = self.take()[1]
            node = ('binary', op, node, self.multiply())
        return node

    def unary(self):
        if self.peek() == '+':
            return ('unary', self.take()[1], self.unary())
        return self.primary()

    def primary(self):
        kind, value, _, _ = self.take()
        if kind == 'number':
            return ('literal', float(value) if '.' in value else int(value))
        if kind == 'string':
            return ('literal', value[1:-1])
        if kind == 'ref':
            if self.peek() == ':':
                self.take(':')
                end = self.take()
                if end[0] != 'ref':
                    raise ValueError('range endpoint')
                return ('range', value, end[1])
            return ('ref', value)
        if kind == 'ident':
            self.take('(')
            args = []
            if self.peek() != ')':
                args.append(self.comparison())
                while self.peek() == ',':
                    self.take(',')
                    args.append(self.comparison())
            self.take(')')
            return ('call', value.upper(), args)
        if value == '(':
            node = self.comparison()
            self.take(')')
            return node
        raise ValueError('expected expression')


def parse(text):
    return Parser(text).parse()
