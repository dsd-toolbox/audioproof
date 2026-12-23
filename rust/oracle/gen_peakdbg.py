"""Stage by stage vectors of design_floor's tone (peak level, order 8, hinf 1.3): input, interpolated signal, bits, decoded, metrics."""
import sys
import numpy as np
sys.path.insert(0, "/src")
from dsd_measure import encode as enc, decode as dec, analyse as an, signals as sg, floor
from dsd_measure.levels import PEAK_DBFS
from vec import Store
out = sys.argv[1]
f0 = sg.coherent_freq(1000, 352800, 2**18)
x = sg.sine(f0, PEAK_DBFS, 88200, int(2.2 * 88200))
up = enc.interpolate(x, 32)
b, a = enc.design_ntf(8, 1.3, fs=2822400)
bits, info = enc.encode(x, 88200, 2822400, order=8, hinf=1.3)
y = dec.decode(bits, 2822400, 352800)
m = an.tone_metrics(y[-2**18 - 3000:-3000], 352800, f0, 2**18)
st = Store()
st.case("peak", args={"f0": f0, "info": info, "metrics": m}, inputs={"x": x, "b": b, "a": a},
        outputs={"up": up, "bits": bits.astype(np.float64), "y": y})
st.save(out)
print(info, m)
