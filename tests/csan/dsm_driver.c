/* Standalone driver for src/dsd_measure/csrc/dsm.c, built with sanitizers or run under valgrind.
 * Input file (little endian doubles/ints): int32 order, int64 n, int64 block, b[order+1], a[order+1], u[n].
 * Writes the n bits (int8) to the output file. The signal is passed in blocks with carried state,
 * like encode.py does, so the state buffers are exercised at their exact size. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int dsm_run(const double *u, signed char *v, size_t n, const double *b, const double *a,
            int order, double *ebuf, double *sbuf, double limit, double *wmax);

static void must(int ok, const char *what) { if (!ok) { fprintf(stderr, "driver: %s\n", what); exit(2); } }

int main(int argc, char **argv)
{
    must(argc == 3, "usage: dsm_driver IN OUT");
    FILE *f = fopen(argv[1], "rb");
    must(f != NULL, "cannot open input");
    int32_t order; int64_t n, block;
    must(fread(&order, 4, 1, f) == 1 && fread(&n, 8, 1, f) == 1 && fread(&block, 8, 1, f) == 1, "short header");
    must(order > 0 && order < 64 && n > 0 && block > 0, "bad header");
    /* exact-size heap blocks, so an overrun of any buffer is a sanitizer report */
    double *b = malloc((order + 1) * sizeof(double)), *a = malloc((order + 1) * sizeof(double));
    double *u = malloc(n * sizeof(double)), *eb = calloc(order, sizeof(double)), *sb = calloc(order, sizeof(double));
    signed char *v = malloc(n);
    must(b && a && u && eb && sb && v, "out of memory");
    must(fread(b, 8, order + 1, f) == (size_t)order + 1 && fread(a, 8, order + 1, f) == (size_t)order + 1
         && fread(u, 8, n, f) == (size_t)n, "short body");
    fclose(f);
    double wmax = 0.0;
    int over = 0;
    for (int64_t s = 0; s < n; s += block) {
        int64_t m = n - s < block ? n - s : block;
        over += dsm_run(u + s, v + s, (size_t)m, b, a, order, eb, sb, 2.0, &wmax);
    }
    f = fopen(argv[2], "wb");
    must(f != NULL && fwrite(v, 1, n, f) == (size_t)n && fclose(f) == 0, "cannot write output");
    printf("dsm_driver: n=%lld order=%d overload=%d wmax=%.6f\n", (long long)n, order, over, wmax);
    free(b); free(a); free(u); free(eb); free(sb); free(v);
    return 0;
}
