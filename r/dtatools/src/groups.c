// What `:=` does for every group (R/assign.R): a column's values at the
// group's rows, the groups' values put together as one column, and the
// commonest values (FOLDS) computed for all the groups at once.

#include <float.h>
#include <math.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>

static int is_dta_num(SEXP x) {
  SEXP class = Rf_getAttrib(x, R_ClassSymbol);
  return TYPEOF(class) == STRSXP && XLENGTH(class) == 1 && !strcmp(CHAR(STRING_ELT(class, 0)), "dta_num");
}

// Row number r[i], counted from 0, of a column of n.
static R_xlen_t row_at(const int *r, R_xlen_t i, R_xlen_t n) {
  if (r[i] < 1 || r[i] > n) Rf_error("dibble: a group has a row the column does not");
  return (R_xlen_t) r[i] - 1;
}

// `x` at `rows` as vec_slice() gives it for a dta_num column: the numbers
// with the attributes restore() (R/dta_num.R) copies. NULL for any other
// column.
SEXP dtatools_slice(SEXP x, SEXP rows) {
  if (TYPEOF(x) != REALSXP || TYPEOF(rows) != INTSXP || !is_dta_num(x) || Rf_getAttrib(x, R_DimSymbol) != R_NilValue)
    return R_NilValue;
  static const char *const copied[] = {"label", "format", "storage", "labels", "label_set", "class"};
  R_xlen_t n = XLENGTH(x), m = XLENGTH(rows);
  const double *v = REAL_RO(x);
  const int *r = INTEGER_RO(rows);
  SEXP out = PROTECT(Rf_allocVector(REALSXP, m));
  double *o = REAL(out);
  for (R_xlen_t i = 0; i < m; i++) o[i] = v[row_at(r, i, n)];
  for (int a = 0; a < 6; a++) {
    SEXP name = Rf_install(copied[a]);
    SEXP value = PROTECT(Rf_getAttrib(x, name));
    if (value != R_NilValue) Rf_setAttrib(out, name, value);
    UNPROTECT(1);
  }
  UNPROTECT(1);
  return out;
}

// Whether a group of `n` rows can keep `value` as R gave it for
// dtatools_combine(): plain numbers, logicals or strings, or a dta_num, n
// of them or one. Anything else needs group_value() first.
SEXP dtatools_plain(SEXP value, SEXP n) {
  int type = TYPEOF(value);
  int plain = (type == REALSXP || type == INTSXP || type == LGLSXP || type == STRSXP) &&
    (XLENGTH(value) == 1 || XLENGTH(value) == Rf_asInteger(n)) &&
    (!Rf_isObject(value) || (type == REALSXP && is_dta_num(value))) &&
    Rf_getAttrib(value, R_DimSymbol) == R_NilValue;
  return Rf_ScalarLogical(plain);
}

enum kind { OTHER, UNTYPED, NUMBERS, STRINGS };

static enum kind kind_of(SEXP value) {
  switch (TYPEOF(value)) {
  case STRSXP: return STRINGS;
  case REALSXP: case INTSXP: return NUMBERS;
  case LGLSXP:
    for (R_xlen_t i = 0; i < XLENGTH(value); i++) if (LOGICAL_RO(value)[i] != NA_LOGICAL) return NUMBERS;
    return UNTYPED;  // logical NAs take the other groups' type
  default: return OTHER;
  }
}

// The place in STORAGE_ORDER (R/assign.R) of the storage dta_num() gives
// `value`: its own, else by its type.
static int storage_of(SEXP value) {
  static const char *const order[] = {"byte", "int", "long", "float", "double"};
  SEXP storage = Rf_getAttrib(value, Rf_install("storage"));
  if (TYPEOF(storage) == STRSXP && XLENGTH(storage) == 1) {
    for (int k = 0; k < 4; k++) if (!strcmp(CHAR(STRING_ELT(storage, 0)), order[k])) return k;
    return 4;
  }
  return Rf_isObject(value) || TYPEOF(value) == REALSXP ? 4 : TYPEOF(value) == INTSXP ? 2 : 0;
}

// What Stata holds of a number: Inf, -Inf and NaN are `.`.
static double held(double v) { return isinf(v) || R_IsNaN(v) ? NA_REAL : v; }

static double number_at(SEXP value, R_xlen_t i) {
  if (TYPEOF(value) == REALSXP) return held(REAL_RO(value)[i]);
  int v = TYPEOF(value) == INTSXP ? INTEGER_RO(value)[i] : LOGICAL_RO(value)[i];
  return v == NA_INTEGER ? NA_REAL : v;
}

// The groups' `values`, each one value or one for every row in its element
// of `groups`, as one plain column of `m` rows. Gives the column, which
// value is the first with a type, and which storages (by their place in
// STORAGE_ORDER) the values have; a column of logical NAs and 0 if none
// has a type; NULL if they are not all numbers or all strings.
SEXP dtatools_combine(SEXP values, SEXP groups, SEXP m_) {
  R_xlen_t G = XLENGTH(values), m = Rf_asInteger(m_), first = 0;
  if (TYPEOF(values) != VECSXP || TYPEOF(groups) != VECSXP || XLENGTH(groups) != G)
    Rf_error("dtatools: expected a value for each group");
  enum kind kind = UNTYPED;
  int seen[5] = {0};
  for (R_xlen_t g = 0; g < G; g++) {
    SEXP value = VECTOR_ELT(values, g);
    enum kind k = kind_of(value);
    if (k == UNTYPED) continue;
    if (k == OTHER || (kind != UNTYPED && k != kind)) return R_NilValue;
    if (kind == UNTYPED) first = g + 1;
    kind = k;
    if (k == NUMBERS) seen[storage_of(value)] = 1;
  }
  SEXP out = PROTECT(Rf_allocVector(VECSXP, 3));
  SEXP column = Rf_allocVector(kind == STRINGS ? STRSXP : kind == NUMBERS ? REALSXP : LGLSXP, m);
  SET_VECTOR_ELT(out, 0, column);
  if (kind == NUMBERS) for (R_xlen_t i = 0; i < m; i++) REAL(column)[i] = NA_REAL;
  if (kind == UNTYPED) for (R_xlen_t i = 0; i < m; i++) LOGICAL(column)[i] = NA_LOGICAL;
  for (R_xlen_t g = 0; g < G && kind != UNTYPED; g++) {
    SEXP value = VECTOR_ELT(values, g), loc = VECTOR_ELT(groups, g);
    if (kind_of(value) == UNTYPED) continue;
    R_xlen_t n = XLENGTH(loc), step = XLENGTH(value) != 1;
    const int *r = INTEGER_RO(loc);
    if (step && XLENGTH(value) != n) Rf_error("dtatools: a group's value does not fit its rows");
    for (R_xlen_t i = 0; i < n; i++) {
      R_xlen_t row = row_at(r, i, m);
      if (kind == NUMBERS) {
        REAL(column)[row] = number_at(value, i * step);
      } else {
        SEXP s = STRING_ELT(value, i * step);
        SET_STRING_ELT(column, row, s == NA_STRING ? R_BlankString : s);
      }
    }
  }
  SET_VECTOR_ELT(out, 1, Rf_ScalarInteger((int) first));
  SEXP storages = SET_VECTOR_ELT(out, 2, Rf_allocVector(LGLSXP, 5));
  memcpy(LOGICAL(storages), seen, sizeof seen);
  UNPROTECT(1);
  return out;
}

// One of the FOLDS of R/assign.R for every group of the `m` selected rows
// (`rows`, NULL for all) of the numbers `x`, as R gives it; `skip` is
// na.rm. With `op`, "-" or "/", the numbers `of` minus or divided by it,
// as Ops.dta_num gives them. Gives one plain column and the numbers of the groups left for R
// to evaluate: the first, whose value has the column's attributes; those
// with no number, or a missing value that is not skipped; and those whose
// value or sum is past the largest double, where R's mean() starts again
// in smaller terms.
SEXP dtatools_fold(SEXP kind, SEXP skip_, SEXP x, SEXP op, SEXP of, SEXP groups, SEXP rows, SEXP m_) {
  static const char *const kinds[] = {"n", "index", "first", "count", "sum", "mean", "max", "min"};
  enum { N, INDEX, FIRST, COUNT, SUM, MEAN, MAX, MIN, NONE };
  int fold = N, skip = Rf_asLogical(skip_);
  while (fold < NONE && strcmp(CHAR(Rf_asChar(kind)), kinds[fold])) fold++;
  if (fold == NONE || TYPEOF(groups) != VECSXP || (fold > INDEX && TYPEOF(x) != REALSXP) ||
      (op != R_NilValue && TYPEOF(of) != REALSXP))
    Rf_error("dtatools: not a value for groups");
  R_xlen_t G = XLENGTH(groups), m = Rf_asInteger(m_), lefts = 0;
  const double *v = fold > INDEX ? REAL_RO(x) : NULL, *a = op != R_NilValue ? REAL_RO(of) : NULL;
  int minus = a && !strcmp(CHAR(Rf_asChar(op)), "-");
  const int *selected = rows == R_NilValue ? NULL : INTEGER_RO(rows);
  SEXP column = PROTECT(Rf_allocVector(REALSXP, m));
  double *o = REAL(column);
  int *left = (int *) R_alloc(G, sizeof(int));
  for (R_xlen_t i = 0; i < m; i++) o[i] = NA_REAL;
  for (R_xlen_t g = 0; g < G; g++) {
    SEXP loc = VECTOR_ELT(groups, g);
    R_xlen_t size = XLENGTH(loc), numbers = 0;
    const int *r = INTEGER_RO(loc);
    int leave = g == 0;
    if (leave) left[lefts++] = 1;
    if (leave || !size) continue;
#define AT(i, column) (selected ? row_at(selected, row_at(r, i, m), XLENGTH(column)) : row_at(r, i, XLENGTH(column)))
#define VALUE(i) v[AT(i, x)]
    double value = (double) size, max = R_NegInf, min = R_PosInf;
    long double sum = 0;
    if (fold == FIRST) {
      value = VALUE(0);
    } else if (fold > FIRST) {
      for (R_xlen_t i = 0; i < size; i++) {
        double one = VALUE(i);
        if (ISNAN(one)) {
          if (skip || fold == COUNT) continue;
          numbers = 0;
          break;
        }
        numbers++;
        sum += one;
        if (one > max) max = one;
        if (one < min) min = one;
      }
      if (fold == COUNT) value = (double) numbers;
      else if (!numbers || !(fabsl(sum) <= DBL_MAX)) leave = 1;
      else if (fold == MAX) value = max;
      else if (fold == MIN) value = min;
      else if (fold == SUM) value = (double) sum;
      else {
        long double mean = sum / numbers, rest = 0;
        for (R_xlen_t i = 0; i < size; i++) if (!ISNAN(VALUE(i))) rest += VALUE(i) - mean;
        value = (double) (mean + rest / numbers);
      }
    }
    if (leave || isinf(value)) {
      left[lefts++] = (int) g + 1;
      continue;
    }
    for (R_xlen_t i = 0; i < size; i++) {
      double one = fold == INDEX ? (double) (i + 1) : value;
      if (a) one = minus ? a[AT(i, of)] - one : a[AT(i, of)] / one;
      o[row_at(r, i, m)] = a && ISNAN(one) ? NA_REAL : held(one);
    }
#undef VALUE
#undef AT
  }
  SEXP out = PROTECT(Rf_allocVector(VECSXP, 2));
  SET_VECTOR_ELT(out, 0, column);
  SEXP numbers = SET_VECTOR_ELT(out, 1, Rf_allocVector(INTSXP, lefts));
  if (lefts) memcpy(INTEGER(numbers), left, lefts * sizeof(int));
  UNPROTECT(2);
  return out;
}
