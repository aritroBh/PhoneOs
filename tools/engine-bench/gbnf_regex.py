"""Turns a GBNF grammar (llama.cpp's dialect) into one regular expression that accepts the same
texts, for an engine that takes no GBNF.

A rule that contains itself cannot become a regular expression: it is written out to a fixed
depth. In Jarvis's reply grammar that is only the value of a tool's arguments, so arguments
nested deeper than DEPTH are the one thing the expression refuses and the grammar allows.
Anything this reader does not know is an error, never a looser expression.
"""

import re

DEPTH = 3  # {"args":{"a":[{"b":1}]}} is depth 3.


class _Reader:
    def __init__(self, text):
        self.text = text
        self.at = 0

    def peek(self):
        return self.text[self.at] if self.at < len(self.text) else ""

    def skip(self):
        while self.peek() in (" ", "\t") and self.peek():
            self.at += 1


HEX = "0123456789abcdefABCDEF"


def _literal_char(r):
    """One character of a literal or a class, escapes resolved."""
    c = r.text[r.at]
    r.at += 1
    if c != "\\":
        return c
    e = r.text[r.at]
    r.at += 1
    if e in "nrt":
        return {"n": "\n", "r": "\r", "t": "\t"}[e]
    if e in 'xuU':
        n = {"x": 2, "u": 4, "U": 8}[e]
        digits = r.text[r.at:r.at + n]
        if len(digits) != n or any(d not in HEX for d in digits):
            raise ValueError("bad escape at %d" % r.at)
        r.at += n
        return chr(int(digits, 16))
    if e in '"[]\\-^/':
        return e
    raise ValueError("unknown escape \\%s" % e)


def _escape(c, in_class=False):
    o = ord(c)
    if o < 0x20 or o == 0x7F:
        return "\\x%02X" % o
    if in_class:
        return "\\" + c if c in "\\]^-[&~" else c
    return "\\" + c if c in "\\^$.|?*+()[]{}/&~#-" and c not in "/&~#-" else c


def _alternatives(r, closing):
    """-> tree: ("alt", [seq...]) where seq is a list of (item, low, high)."""
    out, seq = [], []
    while True:
        r.skip()
        c = r.peek()
        if c == "" or (closing and c == ")"):
            if closing and c != ")":
                raise ValueError("unclosed group")
            out.append(seq)
            return ("alt", out)
        if c == "|":
            r.at += 1
            out.append(seq)
            seq = []
            continue
        if c == '"':
            r.at += 1
            text = ""
            while r.peek() != '"':
                if r.peek() == "":
                    raise ValueError("unclosed literal")
                text += _literal_char(r)
            r.at += 1
            item = ("lit", text)
        elif c == "[":
            r.at += 1
            negated = r.peek() == "^"
            if negated:
                r.at += 1
            ranges = []
            while r.peek() != "]":
                if r.peek() == "":
                    raise ValueError("unclosed class")
                low = _literal_char(r)
                high = low
                if r.peek() == "-" and r.text[r.at + 1:r.at + 2] != "]":
                    r.at += 1
                    high = _literal_char(r)
                ranges.append((low, high))
            r.at += 1
            item = ("class", negated, ranges)
        elif c == "(":
            r.at += 1
            item = _alternatives(r, True)
            r.at += 1
        elif c.isalpha():
            m = re.compile(r"[A-Za-z][A-Za-z0-9-]*").match(r.text, r.at)
            r.at = m.end()
            item = ("rule", m.group())
        else:
            raise ValueError("unknown syntax %r at %d in %r" % (c, r.at, r.text))
        low, high = 1, 1
        c = r.peek()
        if c and c in "?*+":
            r.at += 1
            low, high = {"?": (0, 1), "*": (0, None), "+": (1, None)}[c]
        elif c == "{":
            m = re.compile(r"\{(\d+)(,(\d*))?\}").match(r.text, r.at)
            if not m:
                raise ValueError("bad repetition")
            r.at = m.end()
            low = int(m.group(1))
            high = low if m.group(2) is None else (int(m.group(3)) if m.group(3) else None)
        seq.append((item, low, high))


def parse(gbnf):
    rules = {}
    for line in gbnf.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        name, _, body = line.partition("::=")
        name = name.strip()
        if not _ or name in rules:
            raise ValueError("not a rule: %r" % line)
        rules[name] = _alternatives(_Reader(body), False)
    return rules


def _write(tree, rules, depth, open_rules):
    """The expression for a tree, or None when it can only be written deeper than allowed."""
    kind = tree[0]
    if kind == "lit":
        return "".join(_escape(c) for c in tree[1])
    if kind == "class":
        body = "".join(
            _escape(a, True) if a == b else _escape(a, True) + "-" + _escape(b, True)
            for a, b in tree[2])
        return "[" + ("^" if tree[1] else "") + body + "]"
    if kind == "rule":
        name = tree[1]
        if name not in rules:
            raise ValueError("no rule %s" % name)
        if open_rules.count(name) >= depth:
            return None
        inner = _write(rules[name], rules, depth, open_rules + [name])
        return inner
    alternatives = []
    for seq in tree[1]:
        parts = []
        for item, low, high in seq:
            text = _write(item, rules, depth, open_rules)
            if text is None:
                if low == 0:
                    continue
                parts = None
                break
            if (low, high) != (1, 1):
                single = item[0] == "class" or (item[0] == "lit" and len(item[1]) == 1)
                if not single:
                    text = "(?:" + text + ")"
                text += {(0, 1): "?", (0, None): "*", (1, None): "+"}.get(
                    (low, high), "{%d}" % low if low == high else "{%d,%s}" % (low, "" if high is None else high))
            elif item[0] in ("alt", "rule") and "|" in text:
                text = "(?:" + text + ")"
            parts.append(text)
        if parts is not None:
            alternatives.append("".join(parts))
    if not alternatives:
        return None
    return "|".join(alternatives)


def gbnf_to_regex(gbnf, depth=DEPTH):
    rules = parse(gbnf)
    return _write(("rule", "root"), rules, depth, [])


if __name__ == "__main__":
    import sys
    print(gbnf_to_regex(sys.stdin.read()))
