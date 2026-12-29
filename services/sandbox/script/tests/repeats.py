# Scripts whose calls or result depend on what changes between two runs: the clock, random numbers,
# the order of a set, an address in memory.
# == random
import random
picked = random.sample(range(1, 501), 5)
[get_order(id=f"O{n:04d}")["total"] for n in picked] + [random.random()]

# == now
from datetime import datetime, timezone
a = datetime.now(timezone.utc).isoformat()
get_order(id="O0001")
b = datetime.now(timezone.utc).isoformat()
refund_order(id="O0001", amount=a)
[a, b, str(datetime.now())]

# == set-order
rows = list_orders(page=1)["rows"]
who = {r["customer_id"] for r in rows}
names = [get_customer(id=c)["name"] for c in list(who)[:15]]
names

# == hash
order = sorted(["alpha", "beta", "gamma", "delta", "epsilon"], key=hash)
for word in order:
    tag_customer(id="C001", tag=word)
[order, hash("alpha") % 1000, hash((1, "a")) % 1000]

# == identity
class Row:
    def __init__(self, id):
        self.id = id
rows = [Row(f"O{n:04d}") for n in range(1, 8)]
rows.sort(key=id)
[get_order(id=r.id)["total"] for r in rows] + [repr(rows[0])]

# == errors
seen = []
for id in ["O0001", "O9999", "O0002", "nope"]:
    try:
        seen.append(get_order(id=id)["id"])
    except Exception as error:
        seen.append(str(error))
seen

# == long-chain
at, steps = 1, []
for _ in range(60):
    order = get_order(id=f"O{at:04d}")
    steps.append(at)
    at = (int(order["total"].replace(".", "")) + at) % 500 + 1
steps

# == time-guard
import time
start, done = time.monotonic(), 0
for n in range(1, 21):
    if time.monotonic() - start > 0.005:
        break
    get_order(id=f"O{n:04d}")
    done += 1
[done, time.time()]

# == uncaught
rows = list_orders(page=1, status="paid")["rows"]
get_order(id=rows[0]["id"])
rows[1]["missing"]

# == uuid
import uuid
key = str(uuid.uuid4())
tag_customer(id="C002", tag=key)
get_customer(id="C002")
key
