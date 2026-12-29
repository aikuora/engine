# Twenty questions about the shop in `shop.json`, each a script and what it returns. `every` comes
# before each one.
# == every
def every(tool, **more):
    rows, page = [], 1
    while True:
        got = tool(page=page, **more)
        rows.extend(got["rows"])
        if page >= got["pages"]:
            return rows
        page += 1

# == november
from decimal import Decimal
orders = [o for o in every(list_orders, status="delivered") if o["currency"] == "USD" and o["created_at"].startswith("2026-11")]
{"orders": len(orders), "total": str(sum(Decimal(o["total"]) for o in orders))}
# => {"orders": 57, "total": "20984.66"}

# == best-customers
from collections import defaultdict
from decimal import Decimal
spent = defaultdict(Decimal)
for o in every(list_orders):
    if o["currency"] == "USD" and o["status"] != "cancelled":
        spent[o["customer_id"]] += Decimal(o["total"])
top = sorted(spent.items(), key=lambda kv: kv[1], reverse=True)[:5]
[{"customer_id": c, "total": f"{t:.2f}"} for c, t in top]
# => [{"customer_id": "C050", "total": "4044.03"}, {"customer_id": "C003", "total": "3970.02"}, {"customer_id": "C005", "total": "3883.07"}, {"customer_id": "C015", "total": "3643.30"}, {"customer_id": "C010", "total": "3123.16"}]

# == answer-times
import math
import statistics
waits = sorted(t["minutes_to_answer"] for t in every(list_tickets) if t["minutes_to_answer"] is not None)
{"answered": len(waits), "median": statistics.median(waits), "p95": waits[math.ceil(0.95 * len(waits)) - 1]}
# => {"answered": 209, "median": 1388, "p95": 2713}

# == reconcile
import csv
import io
from collections import defaultdict
from decimal import Decimal
paid = defaultdict(Decimal)
for row in csv.DictReader(io.StringIO(export_payments()["csv"])):
    paid[row["order"]] += Decimal(row["amount"].replace(",", ""))
out = []
for o in every(list_orders):
    if o["id"] in paid and paid[o["id"]] != Decimal(o["total"]):
        out.append({"order": o["id"], "difference": str(Decimal(o["total"]) - paid[o["id"]])})
sorted(out, key=lambda r: r["order"])
# => [{"order": "O0011", "difference": "0.01"}, {"order": "O0037", "difference": "0.01"}, {"order": "O0049", "difference": "0.01"}, {"order": "O0055", "difference": "0.01"}, {"order": "O0107", "difference": "0.01"}, {"order": "O0159", "difference": "0.01"}, {"order": "O0209", "difference": "0.01"}, {"order": "O0229", "difference": "0.01"}, {"order": "O0239", "difference": "0.01"}, {"order": "O0249", "difference": "0.01"}, {"order": "O0281", "difference": "0.01"}, {"order": "O0315", "difference": "0.01"}, {"order": "O0347", "difference": "0.01"}, {"order": "O0375", "difference": "0.01"}, {"order": "O0389", "difference": "0.01"}, {"order": "O0407", "difference": "0.01"}, {"order": "O0417", "difference": "0.01"}, {"order": "O0463", "difference": "0.01"}, {"order": "O0465", "difference": "0.01"}, {"order": "O0473", "difference": "0.01"}, {"order": "O0497", "difference": "0.01"}]

# == order-tickets
import re
from collections import Counter
named = Counter()
for t in every(list_tickets):
    named.update(set(re.findall(r"\bO\d{4}\b", t["subject"])))
{order: n for order, n in named.items() if n > 1}
# => {"O0277": 2, "O0181": 2, "O0216": 2, "O0113": 2, "O0430": 2, "O0167": 2, "O0396": 2, "O0303": 2, "O0468": 3, "O0236": 2, "O0322": 2, "O0436": 3, "O0431": 2, "O0459": 2, "O0297": 2, "O0369": 2, "O0287": 3, "O0308": 2, "O0261": 2, "O0239": 2, "O0215": 3, "O0214": 2, "O0117": 2, "O0478": 2, "O0476": 2, "O0092": 2}

# == weeks
from collections import Counter
from datetime import datetime
weeks = Counter()
for o in every(list_orders, customer_id="C050"):
    year, week, _ = datetime.fromisoformat(o["created_at"].replace("Z", "+00:00")).isocalendar()
    weeks[f"{year}-W{week:02d}"] += 1
dict(sorted(weeks.items()))
# => {"2026-W40": 2, "2026-W41": 1, "2026-W44": 1, "2026-W45": 4, "2026-W46": 3, "2026-W47": 3, "2026-W48": 2, "2026-W51": 1}

# == shipping
from collections import defaultdict
from datetime import datetime
from statistics import mean
def read(s):
    return datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ")
hours = defaultdict(list)
for o in every(list_orders, customer_id="C003"):
    if o["shipped_at"]:
        hours[o["created_at"][:7]].append((read(o["shipped_at"]) - read(o["created_at"])).total_seconds() / 3600)
{month: round(mean(h), 1) for month, h in sorted(hours.items())}
# => {"2026-10": 7.4, "2026-11": 97.0, "2026-12": 74.5}

# == silent-customers
from datetime import datetime, timedelta, timezone
since = datetime(2026, 12, 29, 12, tzinfo=timezone.utc) - timedelta(days=30)
recent = {o["customer_id"] for o in every(list_orders) if datetime.fromisoformat(o["created_at"]) >= since}
silent = {}
for c in every(list_customers):
    if c["id"] not in recent:
        silent.setdefault(c["city"], []).append(c["id"])
for ids in silent.values():
    ids.sort()
silent
# => {"Berlin": ["C001", "C048"], "Madrid": ["C033", "C059"], "Santiago": ["C054"]}

# == stock
from collections import Counter
sold = Counter()
for o in every(list_orders):
    if o["status"] != "cancelled" and o["created_at"] >= "2026-12-01":
        for item in o["items"]:
            sold[item["product_id"]] += item["quantity"]
short = [{"product_id": p["id"], "stock": p["stock"], "sold": sold[p["id"]]} for p in list_products()["rows"] if sold[p["id"]] > p["stock"]]
sorted(short, key=lambda r: r["product_id"])
# => [{"product_id": "P05", "stock": 10, "sold": 15}, {"product_id": "P13", "stock": 10, "sold": 15}]

# == categories
from collections import defaultdict
from decimal import Decimal, ROUND_HALF_UP
category = {p["id"]: p["category"] for p in list_products()["rows"]}
sales = defaultdict(Decimal)
for o in every(list_orders, customer_id="C015"):
    if o["status"] != "cancelled" and o["currency"] == "USD":
        for i in o["items"]:
            sales[category[i["product_id"]]] += Decimal(i["price"]) * i["quantity"]
whole = sum(sales.values())
{c: str((100 * s / whole).quantize(Decimal("0.1"), rounding=ROUND_HALF_UP)) for c, s in sales.items()}
# => {"hats": "26.5", "bags": "66.9", "shirts": "6.6"}

# == night
from datetime import datetime
from zoneinfo import ZoneInfo
zone = ZoneInfo("America/Santiago")
hours = [datetime.fromisoformat(o["created_at"]).astimezone(zone).hour for o in every(list_orders)]
sum(1 for h in hours if h >= 22 or h < 6)
# => 176

# == refund-small
from decimal import Decimal
done, total = [], Decimal("0.00")
for o in every(list_orders, customer_id="C043", status="shipped"):
    if Decimal(o["total"]) < 400:
        refund_order(id=o["id"], amount=o["total"])
        done.append(o["id"])
        total += Decimal(o["total"])
{"refunded": sorted(done), "total": str(total)}
# => {"refunded": ["O0093", "O0149", "O0484"], "total": "269.91"}

# == tag-frequent
from collections import Counter
count = Counter(o["customer_id"] for o in every(list_orders))
frequent = sorted(c for c, n in count.items() if n >= 12)
for c in frequent:
    tag_customer(id=c, tag="frequent")
frequent
# => ["C021", "C028", "C039", "C050"]

# == pairs
from collections import Counter
from itertools import combinations
pairs = Counter()
for o in every(list_orders):
    pairs.update(combinations(sorted({i["product_id"] for i in o["items"]}), 2))
most = max(pairs.values())
{"times": most, "pairs": sorted(list(p) for p, n in pairs.items() if n == most)}
# => {"times": 5, "pairs": [["P16", "P37"]]}

# == city-table
import csv
import io
from decimal import Decimal, ROUND_HALF_UP
customers = every(list_customers)
city = {c["id"]: c["city"] for c in customers}
totals = {}
for o in every(list_orders):
    if o["currency"] == "USD" and o["status"] != "cancelled":
        totals.setdefault(city[o["customer_id"]], []).append(Decimal(o["total"]))
out = io.StringIO()
table = csv.writer(out, lineterminator="\n")
table.writerow(["city", "customers", "orders", "average"])
for name in sorted(set(city.values())):
    t = totals[name]
    average = (sum(t) / len(t)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    table.writerow([name, sum(1 for c in city.values() if c == name), len(t), average])
out.getvalue()
# => "city,customers,orders,average\nAustin,10,49,416.53\nBerlin,11,45,399.08\nBogota,8,40,335.45\nLima,10,35,386.02\nMadrid,12,55,436.82\nSantiago,9,37,332.95\n"

# == quiet-days
from collections import Counter
from datetime import date, timedelta
daily = Counter(date.fromisoformat(o["created_at"][:10]) for o in every(list_orders))
day, last = min(daily), max(daily)
best, run, start = (0, None), 0, None
while day <= last:
    if daily[day] <= 5:
        if run == 0:
            start = day
        run += 1
        if run > best[0]:
            best = (run, start)
    else:
        run = 0
    day += timedelta(days=1)
{"from": best[1].isoformat(), "days": best[0]}
# => {"from": "2026-11-19", "days": 4}

# == methods
import csv
from decimal import Decimal
paid = {}
for row in csv.DictReader(export_payments()["csv"].splitlines()):
    month = paid.setdefault(row["paid_on"][:7], {})
    month[row["method"]] = month.get(row["method"], Decimal(0)) + Decimal(row["amount"].replace(",", ""))
{m: {k: f"{v:.2f}" for k, v in by.items()} for m, by in paid.items()}
# => {"2026-11": {"cash": "8840.56", "card": "17852.47", "transfer": "14875.40"}, "2026-12": {"card": "7417.90", "transfer": "8097.08", "cash": "5080.05"}, "2026-10": {"cash": "9263.98", "transfer": "13402.75", "card": "11015.24"}}

# == stuck
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from decimal import Decimal

@dataclass
class Stuck:
    id: str
    created: datetime
    usd: Decimal

limit = datetime(2026, 12, 29, 12, tzinfo=timezone.utc) - timedelta(days=30)
stuck = []
for o in every(list_orders, status="paid"):
    created = datetime.fromisoformat(o["created_at"])
    if created < limit:
        stuck.append(Stuck(o["id"], created, Decimal(o["total"]) if o["currency"] == "USD" else Decimal(0)))
stuck.sort(key=lambda s: s.created)
{"count": len(stuck), "oldest": stuck[0].id, "value_usd": str(sum(s.usd for s in stuck))}
# => {"count": 68, "oldest": "O0337", "value_usd": "17701.79"}

# == tax
from decimal import Decimal, ROUND_HALF_UP
segment = {c["id"]: c["segment"] for c in every(list_customers)}

class Split:
    def __init__(self):
        self.net = Decimal("0.00")
        self.tax = Decimal("0.00")

    def add(self, total):
        net = (total / Decimal("1.19")).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        self.net += net
        self.tax += total - net

by = {}
for o in every(list_orders, status="delivered"):
    if o["currency"] == "USD":
        by.setdefault(segment[o["customer_id"]], Split()).add(Decimal(o["total"]))
{s: {"net": str(x.net), "tax": str(x.tax)} for s, x in by.items()}
# => {"retail": {"net": "15219.26", "tax": "2891.65"}, "online": {"net": "14462.04", "tax": "2747.80"}, "wholesale": {"net": "14596.19", "tax": "2773.27"}}

# == moving-average
from collections import Counter, deque
from datetime import date, timedelta

def days(first, last):
    while first <= last:
        yield first
        first += timedelta(days=1)

daily = Counter(date.fromisoformat(o["created_at"][:10]) for o in every(list_orders))
window, best = deque(maxlen=7), (0, None)
for day in days(min(daily), max(daily)):
    window.append(daily[day])
    if len(window) == 7 and sum(window) > best[0]:
        best = (sum(window), day)
{"day": str(best[1]), "average": round(best[0] / 7, 2)}
# => {"day": "2026-11-29", "average": 9.43}
