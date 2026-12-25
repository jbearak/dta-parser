// What `:=` does for every group (R/assign.R): a column's values at the
// group's rows, and the groups' values put together as one column.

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
