"""Cell storage, calculation, and formula fill."""
from .addresses import canonical, decode, shift
from .evaluator import evaluate
from .lexer import tokenize
from .parser import parse


class Workbook:
    def __init__(self):
        self.cells = {}
        self.cache = {}

    def set(self, address, value):
        address = canonical(address)
        if not isinstance(value, (str, int, float)):
            raise ValueError('cell value must be number or text')
        self.cells[address] = value
        self.cache.pop(address, None)

    def get(self, address):
        return self._get(canonical(address), set())

    def _get(self, address, active):
        address = canonical(address)
        if address in active:
            return '#VALUE!'
        if address in self.cache:
            return self.cache[address]
        value = self.cells.get(address, 0)
        if isinstance(value, str) and value.startswith('='):
            try:
                node = parse(value[1:])
            except ValueError:
                return '#PARSE!'
            active.add(address)
            try:
                value = evaluate(node, lambda ref: self._get(ref, active))
                if isinstance(value, list):
                    value = '#VALUE!'
            finally:
                active.remove(address)
        self.cache[address] = value
        return value

    def copy(self, source, destination):
        source = canonical(source)
        destination = canonical(destination)
        value = self.cells.get(source, 0)
        if isinstance(value, str) and value.startswith('='):
            sc, sr, _, _ = decode(source)
            dc, dr, _, _ = decode(destination)
            text = value[1:]
            tokens = tokenize(text)
            parts = []
            previous = 0
            for kind, raw, start, end in tokens:
                if kind == 'ref':
                    parts.extend((text[previous:start], raw))
                    previous = end
            parts.append(text[previous:])
            value = '=' + ''.join(parts)
        self.set(destination, value)
