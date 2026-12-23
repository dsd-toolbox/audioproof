import json, resource, sys, time
sys.path.insert(0, "/src")
from dsd_measure import fileanalysis
t = time.time()
r = fileanalysis.analyse_file(sys.argv[1], name="t")
print("wall %.1f s, peak RSS %d MB" % (time.time() - t, resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // 1024))
json.dump(r, open(sys.argv[2], "w"), default=float)
