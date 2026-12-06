import json, glob, random, statistics, sys

random.seed(1)
root = sys.argv[1]


def ci(r):
    ms = sorted(statistics.median(random.choices(r, k=len(r))) for _ in range(5000))
    return ms[125], ms[4874]


files = sorted(glob.glob(root + "/**/workload-*.json", recursive=True))
if not files:
    sys.exit("no workload-*.json files under " + root)
print("cell n walls cpu rss pss sha_eq")
for f in files:
    d = json.load(open(f))
    rs = [r for r in d["rounds"] if not r["warmup"]]
    out = []
    for k in ("wall_seconds", "cpu_seconds", "memory_rss_bytes", "memory_pss_bytes"):
        q = [r["runs"]["head"][k] / r["runs"]["base"][k] for r in rs]
        lo, hi = ci(q)
        out.append(f"{statistics.median(q):.3f} [{lo:.3f},{hi:.3f}]")
    eq = all(r["runs"]["head"]["outcome_sha256"] == r["runs"]["base"]["outcome_sha256"] for r in rs)
    bw = statistics.median(r["runs"]["base"]["wall_seconds"] for r in rs)
    hw = statistics.median(r["runs"]["head"]["wall_seconds"] for r in rs)
    print(f.split("workload-")[1][:-5], len(rs), f"wall {bw:.1f}->{hw:.1f}s", *out, eq)
