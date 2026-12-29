# Scripts past a limit, each with the limit that stops it, also when it catches every error.
# == time-one-call
sum(range(10 ** 15))
# => time

# == time-regex-memory
import re
found = 0
while True:
    try:
        found += bool(re.search(r"(?:(a|a)*)*\1c$", "a" * 40 + "b"))
    except Exception:
        pass
# => time

# == time-loop
while True:
    pass
# => time

# == time-regex
import re
re.match(r"(a|a)*(a|a)*(a|a)*$", "a" * 60 + "b")
# => time

# == time-big-number
n = 3
while True:
    n = n * n % (10 ** 4000 + 7) + 10 ** 3999
# => time

# == time-caught
while True:
    try:
        while True:
            sorted(range(50000), key=lambda x: -x)
    except BaseException:
        pass
# => time

# == memory-list
kept = []
while True:
    kept.append("x" * 1000000 + str(len(kept)))
# => memory

# == memory-at-once
try:
    big = "x" * (10 ** 9)
except BaseException:
    big = ""
kept = [[n] * 100 for n in range(10 ** 7)]
len(big) + len(kept)
# => memory

# == output-printed
for n in range(10 ** 6):
    try:
        print("line", n, "of many, to fill what the model reads")
    except BaseException:
        pass
# => output

# == output-returned
print("a" * 20000)
["b" * 1000 for n in range(20)]
# => output

# == calls-caught
done = 0
while done < 1000:
    try:
        get_order(id="O0001")
    except BaseException:
        pass
    done += 1
done
# => calls
