"""dsd-measure: reproducible measurements for DSD and PCM converters."""

__version__ = "0.1.4"
#: Version of the reference chain (modulator, decoder, analysers). Bump on any change that
#: can alter a result, so old and new results are never silently mixed.
#: 3: the modulator's coefficients are stored (data/ntf.json); x86-64 results are those of 2, ARM results are not.
REFERENCE_CHAIN_VERSION = "3"
