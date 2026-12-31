import sys

order = []
waiting = []
for number, line in enumerate(line for line in sys.stdin if line.strip()):
    if line[0] == "B":
        waiting.append(number)
    else:
        order += [number] + waiting
        waiting = []
print(",".join(map(str, order + waiting)))
