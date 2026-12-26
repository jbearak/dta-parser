// Missing codes and Stata order keys for R vectors.
//
// dtatools stores `.` as NA_real_ and `.a` to `.z` as NA_real_ with the
// letter in bits 32 to 39 (haven's tagged_na layout). These functions
// read that payload from any double vector, classed or not.

#include <stdint.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>

// 0 for a number, 1 for `.` (NA, or any other NaN), 2 to 27 for `.a` to `.z`.
static int code_of(double x) {
  if (!ISNAN(x)) return 0;
  uint64_t bits;
  memcpy(&bits, &x, sizeof bits);
  unsigned tag = (unsigned) ((bits >> 32) & 0xff);
  if ((uint32_t) bits == 1954 && tag >= 'a' && tag <= 'z') return (int) (tag - 'a') + 2;
  return 1;
}

// For combine.c. The loops here call code_of, which a compiler can put
// in line: not so a function other files see, in a shared library.
int dtatools_code_of(double x) { return code_of(x); }

// The code and the value of element i of an integer or logical vector.
static int code_at(SEXP x, R_xlen_t i) {
  switch (TYPEOF(x)) {
  case INTSXP: return INTEGER(x)[i] == NA_INTEGER;
  case LGLSXP: return LOGICAL(x)[i] == NA_LOGICAL;
  default: return 0;
  }
}

static double value_at(SEXP x, R_xlen_t i) {
  switch (TYPEOF(x)) {
  case INTSXP: return INTEGER(x)[i];
  case LGLSXP: return LOGICAL(x)[i];
  default: return 0;
  }
}

static void check_numeric(SEXP x) {
  int t = TYPEOF(x);
  if (t != REALSXP && t != INTSXP && t != LGLSXP && t != NILSXP)
    Rf_error("expected a numeric vector, not %s", Rf_type2char(t));
}

SEXP dtatools_codes(SEXP x) {
  check_numeric(x);
  R_xlen_t n = Rf_xlength(x); // 0 for NULL, where XLENGTH is an error
  SEXP out = PROTECT(Rf_allocVector(INTSXP, n));
  int *o = INTEGER(out);
  const double *v = TYPEOF(x) == REALSXP ? REAL_RO(x) : NULL;
  for (R_xlen_t i = 0; i < n; i++) o[i] = v ? code_of(v[i]) : code_at(x, i);
  UNPROTECT(1);
  return out;
}

static double key_of_code(int code) {
  uint64_t bits = 0x7fe0000000000000ULL + ((uint64_t) (code - 1) << 40);
  double key;
  memcpy(&key, &bits, sizeof key);
  return key;
}

// The keys of n doubles, as dtatools_keys() gives them. `out` may be `v`.
void dtatools_fill_keys(const double *v, double *out, R_xlen_t n, int keep_na) {
  const double dot = keep_na ? NA_REAL : key_of_code(1);
  for (R_xlen_t i = 0; i < n; i++) {
    int code = code_of(v[i]);
    double key = code == 1 ? dot : key_of_code(code);
    out[i] = ISNAN(v[i]) ? key : v[i];
  }
}

// Keys that sort and compare as Stata does: numbers as themselves, and
// `.` to `.z` as the doubles Stata itself stores for them, which are
// finite, increasing, and above every number Stata stores. With
// keep_na, `.` stays NA (for match(): `x %in% NA` finds `.`).
SEXP dtatools_keys(SEXP x, SEXP keep_na) {
  check_numeric(x);
  int na = Rf_asLogical(keep_na) == TRUE;
  R_xlen_t n = Rf_xlength(x);
  SEXP out = PROTECT(Rf_allocVector(REALSXP, n));
  double *o = REAL(out);
  if (TYPEOF(x) == REALSXP) dtatools_fill_keys(REAL_RO(x), o, n, na);
  else for (R_xlen_t i = 0; i < n; i++) o[i] = code_at(x, i) == 0 ? value_at(x, i) : na ? NA_REAL : key_of_code(1);
  UNPROTECT(1);
  return out;
}

// The doubles for missing codes (1 to 27), as dtatools stores them.
SEXP dtatools_missing(SEXP codes) {
  R_xlen_t n = XLENGTH(codes);
  SEXP out = PROTECT(Rf_allocVector(REALSXP, n));
  double *o = REAL(out);
  const int *c = INTEGER(codes);
  for (R_xlen_t i = 0; i < n; i++) {
    uint64_t bits = 0x7ff00000000007a2ULL;  // NA_real_
    if (c[i] >= 2 && c[i] <= 27) bits |= (uint64_t) ('a' + c[i] - 2) << 32;
    memcpy(&o[i], &bits, sizeof bits);
  }
  UNPROTECT(1);
  return out;
}
