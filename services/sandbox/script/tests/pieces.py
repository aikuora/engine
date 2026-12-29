# Small uses of Python and its standard library, each a script and what it returns.
# == any-all-zip
[any(x > 1 for x in [1, 2]), all([]), list(zip('ab', [1, 2], strict=True)), list(map(str, [1]))]
# => [true, true, [["a", 1], ["b", 2]], ["1"]]

# == asyncio-gather
import asyncio
async def f(n):
    return n * 2
async def main():
    return await asyncio.gather(f(1), f(2))
asyncio.run(main())
# => [2, 4]

# == base64
import base64
base64.b64encode(b'ab').decode()
# => "YWI="

# == big-sum
sum(n * n for n in range(200000))
# => 2666646666700000

# == bisect
import bisect
bisect.bisect_left([1, 3, 5], 3)
# => 1

# == calendar
import calendar
calendar.monthrange(2026, 2)[1]
# => 28

# == classmethod
class A:
    @classmethod
    def b(cls):
        return cls.__name__
A.b()
# => "A"

# == closure
def f():
    n = 0
    def g():
        nonlocal n
        n += 1
        return n
    return g
g = f()
g()
g()
# => 2

# == copy
import copy
a = {'x': [1]}
b = copy.deepcopy(a)
b['x'].append(2)
a
# => {"x": [1]}

# == counter
from collections import Counter
Counter('hello').most_common(1)
# => [["l", 2]]

# == csv-lines
import csv
list(csv.reader(['a,b', '"1,0",2']))
# => [["a", "b"], ["1,0", "2"]]

# == csv-write
import csv, io
f = io.StringIO()
csv.writer(f).writerow(['a', 'b,c'])
f.getvalue()
# => "a,\"b,c\"\r\n"

# == dataclass
from dataclasses import dataclass, asdict
@dataclass
class A:
    x: int
    y: str = 'b'
asdict(A(1))
# => {"x": 1, "y": "b"}

# == dataclass-field
from dataclasses import dataclass, field
@dataclass
class A:
    x: list = field(default_factory=list)
a = A()
a.x.append(1)
a.x
# => [1]

# == date-replace
from datetime import datetime, timedelta
str((datetime(2026, 12, 15, 9, 1).replace(day=1, hour=0, minute=0) - timedelta(days=1)).date())
# => "2026-11-30"

# == decimal
from decimal import Decimal, ROUND_HALF_UP
str((Decimal('10') / 3).quantize(Decimal('0.01'), rounding=ROUND_HALF_UP))
# => "3.33"

# == decorator
import functools
def twice(f):
    @functools.wraps(f)
    def g(*a):
        return f(*a) * 2
    return g
@twice
def h(x):
    return x
h(4)
# => 8

# == defaultdict
from collections import defaultdict
d = defaultdict(lambda: defaultdict(int))
d['a']['b'] += 1
d
# => {"a": {"b": 1}}

# == del
d = {'a': 1, 'b': 2}
del d['a']
d
# => {"b": 2}

# == deque
from collections import deque
d = deque([1, 2, 3], maxlen=2)
list(d)
# => [2, 3]

# == dict-methods
d = {'a': 1}
d |= {'b': 2}
d.setdefault('c', 3)
[d.pop('a'), list(reversed(d)), dict.fromkeys('xy', 0)]
# => [1, ["c", "b"], {"x": 0, "y": 0}]

# == dict-slice-sort
d = {'a': 3, 'b': 5}
dict(sorted(d.items(), key=lambda kv: (-kv[1], kv[0]))[:1])
# => {"b": 5}

# == difflib
from difflib import SequenceMatcher
round(SequenceMatcher(None, 'abcd', 'abce').ratio(), 2)
# => 0.75

# == dunder-lt
class V:
    def __init__(self, n):
        self.n = n
    def __lt__(self, o):
        return self.n < o.n
    def __eq__(self, o):
        return self.n == o.n
min(V(2), V(1)).n
# => 1

# == enum
from enum import Enum
class S(Enum):
    A = 'a'
S('a').name
# => "A"

# == eval
eval('1 + 2')
# => 3

# == f-string
x = 1234567.891
f'{x:,.2f} {x!r} {5:>4} {0.256:.1%}'
# => "1,234,567.89 1234567.891    5 25.6%"

# == format
'{:,.2f} {n}'.format(1234.5, n='a')
# => "1,234.50 a"

# == fractions
from fractions import Fraction
str(Fraction(1, 3) + 1)
# => "4/3"

# == fromisoformat
from datetime import datetime
str(datetime.fromisoformat('2026-12-01T10:00:00Z'))
# => "2026-12-01 10:00:00+00:00"

# == generator
def f():
    yield 1
    yield 2
list(f())
# => [1, 2]

# == getattr
class A:
    x = 1
[getattr(A(), 'x'), hasattr(A(), 'y'), isinstance(A(), A)]
# => [1, false, true]

# == global
n = 0
def f():
    global n
    n += 1
f()
n
# => 1

# == groupby
from itertools import groupby
{k: len(list(g)) for k, g in groupby('aabb')}
# => {"a": 2, "b": 2}

# == hashlib
import hashlib
hashlib.sha256(b'a').hexdigest()[:8]
# => "ca978112"

# == heapq
import heapq
heapq.nlargest(2, [3, 1, 2])
# => [3, 2]

# == inherit
class A:
    def f(self):
        return 1
class B(A):
    def f(self):
        return super().f() + 1
B().f()
# => 2

# == io-csv
import csv, io
list(csv.DictReader(io.StringIO('a,b\n1,2\n')))
# => [{"a": "1", "b": "2"}]

# == isocalendar
from datetime import date
list(date(2026, 12, 1).isocalendar())
# => [2026, 49, 2]

# == itemgetter
from operator import itemgetter
sorted([{'a': 2}, {'a': 1}], key=itemgetter('a'))
# => [{"a": 1}, {"a": 2}]

# == itertools
from itertools import chain, islice, accumulate, zip_longest, product
[list(chain([1], [2])), list(islice(range(9), 2)), list(accumulate([1, 2, 3])), list(zip_longest([1], [2, 3])), len(list(product('ab', repeat=2)))]
# => [[1, 2], [0, 1], [1, 3, 6], [[1, 2], [null, 3]], 4]

# == itertools-count
from itertools import count, takewhile
list(takewhile(lambda n: n < 3, count()))
# => [0, 1, 2]

# == json-default
import json, datetime
json.dumps({'a': datetime.date(2026, 1, 1)}, default=str)
# => "{\"a\": \"2026-01-01\"}"

# == json-dumps
import json
json.dumps({'b': 1, 'a': [1.5, None, True]}, sort_keys=True, indent=2)
# => "{\n  \"a\": [\n    1.5,\n    null,\n    true\n  ],\n  \"b\": 1\n}"

# == lambda-sort
sorted([{'a': 2}, {'a': 1}], key=lambda r: r['a'])
# => [{"a": 1}, {"a": 2}]

# == lru-cache
from functools import lru_cache
@lru_cache(maxsize=None)
def fib(n):
    return n if n < 2 else fib(n - 1) + fib(n - 2)
fib(50)
# => 12586269025

# == main-guard
def main():
    return 7
if __name__ == '__main__':
    r = main()
r
# => 7

# == match
match {'a': 1}:
    case {'a': n}:
        r = n
    case _:
        r = 0
r
# => 1

# == math
import math
[math.ceil(1.2), math.isclose(0.1 + 0.2, 0.3), math.fsum([0.1] * 10), math.inf > 1]
# => [2, true, 1.0, true]

# == namedtuple
from collections import namedtuple
P = namedtuple('P', 'a b')
P(1, 2).b
# => 2

# == nested-comprehension
{k: [v for v in range(k)] for k in range(3)}
# => {"0": [], "1": [0], "2": [0, 1]}

# == ordereddict
from collections import OrderedDict
list(OrderedDict(a=1).items())
# => [["a", 1]]

# == own-exception
class Bad(Exception):
    pass
try:
    raise Bad('x')
except Bad as e:
    r = str(e)
r
# => "x"

# == pairwise
from itertools import pairwise, batched
[list(pairwise([1, 2, 3])), list(batched([1, 2, 3], 2))]
# => [[[1, 2], [2, 3]], [[1, 2], [3]]]

# == partial
from functools import partial
partial(int, base=2)('101')
# => 5

# == percent-format
'%05.1f %s' % (3.14159, 'a')
# => "003.1 a"

# == print-sep
print('a', 'b', sep='-', end='.')
1
# => 1

# == property
class A:
    @property
    def b(self):
        return 3
A().b
# => 3

# == quantiles
import statistics
statistics.quantiles([1, 2, 3, 4, 5], n=4)
# => [1.5, 3.0, 4.5]

# == random-seed
import random
random.seed(1)
len([random.randint(1, 6) for _ in range(3)])
# => 3

# == re-named
import re
re.search(r'(?P<y>\d{4})-(\d\d)', 'on 2026-12').groupdict()
# => {"y": "2026"}

# == re-sub-function
import re
re.sub(r'\d+', lambda m: str(int(m.group()) * 2), 'a1 b22')
# => "a2 b44"

# == reduce
from functools import reduce
reduce(lambda a, b: a * b, [1, 2, 3, 4])
# => 24

# == set-methods
sorted(({1, 2} | {3}) - {1} ^ {9})
# => [2, 3, 9]

# == star-args
def f(a, *b, c=1, **d):
    return [a, list(b), c, d]
f(1, 2, 3, c=4, e=5)
# => [1, [2, 3], 4, {"e": 5}]

# == staticmethod
class A:
    @staticmethod
    def b():
        return 3
A.b()
# => 3

# == statistics
import statistics as s
[s.mean([1, 2, 4]), s.median([1, 2, 4]), round(s.stdev([1, 2, 4]), 6)]
# => [2.3333333333333335, 2, 1.527525]

# == str-methods
['a-b'.partition('-')[2], 'ab'.zfill(4), 'x=1'.removeprefix('x='), ' a '.strip().title(), 'a,b'.rsplit(',', 1)[0], 'Ñ'.casefold()]
# => ["b", "00ab", "1", "A", "a", "\u00f1"]

# == strftime
from datetime import datetime
datetime(2026, 12, 1).strftime('%Y-%m %B %a %j')
# => "2026-12 December Tue 335"

# == string
import string
string.ascii_lowercase[:3]
# => "abc"

# == strptime
from datetime import datetime
str(datetime.strptime('01/02/2026 10:30', '%d/%m/%Y %H:%M'))
# => "2026-02-01 10:30:00"

# == sys
import sys
sys.version_info[0]
# => 3

# == textwrap
import textwrap
textwrap.dedent('  a\n  b')
# => "a\nb"

# == timedelta-divide
from datetime import timedelta
timedelta(hours=5) / timedelta(hours=2)
# => 2.5

# == timestamp
from datetime import datetime, timezone
[datetime.fromtimestamp(0, tz=timezone.utc).isoformat(), datetime(2026, 1, 1, tzinfo=timezone.utc).timestamp()]
# => ["1970-01-01T00:00:00+00:00", 1767225600.0]

# == traceback
import traceback
try:
    1 / 0
except Exception:
    r = 'ZeroDivisionError' in traceback.format_exc()
r
# => true

# == try-finally
r = []
try:
    1 / 0
except ZeroDivisionError as e:
    r.append(str(e))
finally:
    r.append('end')
r
# => ["division by zero", "end"]

# == typing
from typing import Any, Optional
def f(x: Optional[int] = None) -> dict[str, Any]:
    return {'x': x}
f()
# => {"x": null}

# == typing-namedtuple
from typing import NamedTuple
class P(NamedTuple):
    a: int
    b: int = 2
P(1).b
# => 2

# == unpack
a, *b = [1, 2, 3]
[a, b, {**{'x': 1}, 'y': 2}]
# => [1, [2, 3], {"x": 1, "y": 2}]

# == url
from urllib.parse import urlencode, urlparse
[urlencode({'a': 'b c'}), urlparse('https://a.b/c?d=1').netloc]
# => ["a=b+c", "a.b"]

# == uuid
import uuid
len(str(uuid.uuid4()))
# => 36

# == walrus
[y for x in range(5) if (y := x * 2) > 4]
# => [6, 8]

# == weekday
from datetime import date
[date(2026, 12, 1).weekday(), date(2026, 12, 1).isoweekday()]
# => [1, 2]

# == with-own
class C:
    def __enter__(self):
        return 5
    def __exit__(self, *a):
        return False
with C() as x:
    y = x
y
# => 5

# == zoneinfo
from datetime import datetime
from zoneinfo import ZoneInfo
str(datetime(2026, 12, 1, tzinfo=ZoneInfo('America/Santiago')))
# => "2026-12-01 00:00:00-03:00"
