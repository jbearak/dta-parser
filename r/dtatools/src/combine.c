// Combining dta_num columns: the usual cases of the class's vctrs methods
// (dta_num.R), which run once or more for each column of each file
// combined. Each gives what the method's R code gives, or NULL for that
// code to run, and raise any error.

#include <limits.h>
#include <math.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>

SEXP dtatools_keys(SEXP x, SEXP keep_na);
int dtatools_code_of(double x);

enum { LABEL, FORMAT, STORAGE, LABELS, LABEL_SET, N_ATTRIBUTES };
static const char *const ATTRIBUTES[] = {"label", "format", "storage", "labels", "label_set"};  // DTA_ATTRIBUTES

static SEXP attribute(SEXP x, int which) {
  return Rf_getAttrib(x, Rf_install(ATTRIBUTES[which]));
}

// Give x these attributes (R_NilValue for none), which the caller
// protects, and the class.
static SEXP set_attributes(SEXP x, const SEXP *values) {
  PROTECT(x);
  for (int i = 0; i < N_ATTRIBUTES; i++) Rf_setAttrib(x, Rf_install(ATTRIBUTES[i]), values[i]);
  SEXP class = PROTECT(Rf_mkString("dta_num"));
  Rf_setAttrib(x, R_ClassSymbol, class);
  UNPROTECT(2);
  return x;
}

// x with the dta_num attributes of `from` and the class, as R's
// `attr(x, a) <- attr(from, a)` for each; other attributes of x, its
// names, stay. As there, x is changed in place only when nothing but the
// caller's own argument holds it.
SEXP dtatools_restore(SEXP x, SEXP from) {
  SEXP values[N_ATTRIBUTES];
  PROTECT(x);  // from the C callers, and a name's first use allocates
  for (int i = 0; i < N_ATTRIBUTES; i++) values[i] = attribute(from, i);
  SEXP out = set_attributes(MAYBE_SHARED(x) ? Rf_shallow_duplicate(x) : x, values);
  UNPROTECT(1);
  return out;
}

// Equal to the bit in type, values and attributes, in the same order.
static int same_bits(SEXP x, SEXP y) {
  return R_compute_identical(x, y, 1 | 2 | 4);  // IDENT_NUM_AS_BITS, IDENT_NA_AS_BITS, IDENT_ATTR_BY_ORDER
}

// An empty double with x's attributes, to compare those alone.
static SEXP attributes_of(SEXP x) {
  SEXP out = PROTECT(Rf_allocVector(REALSXP, 0));
  SHALLOW_DUPLICATE_ATTRIB(out, x);
  UNPROTECT(1);
  return out;
}

static int only_names(SEXP x) {
  SEXP rest = PROTECT(attributes_of(x)), none = PROTECT(Rf_allocVector(REALSXP, 0));
  Rf_setAttrib(rest, R_NamesSymbol, R_NilValue);
  int only = same_bits(rest, none);
  UNPROTECT(2);
  return only;
}

// The place of x's storage among byte, int, long, float and double (none
// is double); -1 for anything else.
enum { LONG = 2, FLOAT = 3, DOUBLE = 4 };
static const char *const STORAGES[] = {"byte", "int", "long", "float", "double"};  // STORAGE_ORDER

static int storage_of(SEXP x) {
  SEXP s = attribute(x, STORAGE);
  if (s == R_NilValue) return DOUBLE;
  if (TYPEOF(s) != STRSXP || XLENGTH(s) != 1) return -1;
  for (int i = 0; i < 5; i++) if (strcmp(CHAR(STRING_ELT(s, 0)), STORAGES[i]) == 0) return i;
  return -1;
}

// Whether x and y are one code, and whether x comes before y, as their
// keys (dtatools_keys) compare: numbers, then `.` and .a to .z.
static int same_code(double x, double y) {
  return x == y || (ISNAN(x) && ISNAN(y) && dtatools_code_of(x) == dtatools_code_of(y));
}

static int before(double x, double y) {
  return x < y || (ISNAN(y) && dtatools_code_of(x) < dtatools_code_of(y));
}

// Two label sets as merged_labels() merges them: a, then the codes only b
// has. `a` itself when there are none. NULL for a code with two texts, or
// a set that is empty or not a plain double with names.
static SEXP merge(SEXP a, SEXP b) {
  if ((a != R_NilValue && Rf_xlength(a) == 0) || (b != R_NilValue && Rf_xlength(b) == 0)) return R_NilValue;
  if (b == R_NilValue) return a;
  if (a == R_NilValue) return b;
  if (TYPEOF(a) != REALSXP || TYPEOF(b) != REALSXP || Rf_isObject(b) || !only_names(a)) return R_NilValue;
  R_xlen_t n = XLENGTH(a), m = XLENGTH(b), same = 0, added = 0;
  SEXP atext = PROTECT(Rf_getAttrib(a, R_NamesSymbol)), btext = PROTECT(Rf_getAttrib(b, R_NamesSymbol));
  if (TYPEOF(atext) != STRSXP || TYPEOF(btext) != STRSXP || n > INT_MAX || m > INT_MAX) {
    UNPROTECT(2);
    return R_NilValue;
  }
  // Two files' sets are mostly the same one in code order, which needs no
  // hashing. R keeps one copy of each string, so equal texts are one pointer.
  const double *p = REAL_RO(a), *q = REAL_RO(b);
  while (same < m && same < n && same_code(p[same], q[same]) && (same == 0 || before(p[same - 1], p[same])) &&
         STRING_ELT(atext, same) == STRING_ELT(btext, same)) same++;
  if (same == m) {
    UNPROTECT(2);
    return a;
  }
  SEXP keep = PROTECT(Rf_ScalarLogical(FALSE));
  SEXP akeys = PROTECT(dtatools_keys(a, keep)), bkeys = PROTECT(dtatools_keys(b, keep));
  SEXP at = PROTECT(Rf_match(akeys, bkeys, 0));
  const int *k = INTEGER_RO(at);
  for (R_xlen_t j = 0; j < m; j++) {
    if (k[j] == 0) added++;
    else if (STRING_ELT(atext, k[j] - 1) != STRING_ELT(btext, j)) {
      UNPROTECT(6);
      return R_NilValue;
    }
  }
  if (added == 0) {
    UNPROTECT(6);
    return a;
  }
  SEXP out = PROTECT(Rf_allocVector(REALSXP, n + added)), text = PROTECT(Rf_allocVector(STRSXP, n + added));
  if (n) memcpy(REAL(out), REAL_RO(a), n * sizeof(double));
  for (R_xlen_t i = 0; i < n; i++) SET_STRING_ELT(text, i, STRING_ELT(atext, i));
  for (R_xlen_t j = 0; j < m; j++) {
    if (k[j] != 0) continue;
    REAL(out)[n] = REAL_RO(b)[j];
    SET_STRING_ELT(text, n++, STRING_ELT(btext, j));
  }
  Rf_setAttrib(out, R_NamesSymbol, text);
  UNPROTECT(8);
  return out;
}

// vec_ptype(x): no values, the dta_num attributes.
SEXP dtatools_ptype(SEXP x) {
  if (TYPEOF(x) != REALSXP || Rf_getAttrib(x, R_NamesSymbol) != R_NilValue || Rf_getAttrib(x, R_DimSymbol) != R_NilValue)
    return R_NilValue;
  return dtatools_restore(Rf_allocVector(REALSXP, 0), x);
}

// vec_ptype2(x, y): the type that holds both (combined_attributes()).
SEXP dtatools_ptype2(SEXP x, SEXP y) {
  int s = storage_of(x), t = storage_of(y), wide = s > t ? s : t;
  if (s < 0 || t < 0) return R_NilValue;
  if (wide == FLOAT && (s == LONG || t == LONG)) wide = DOUBLE;
  SEXP values[N_ATTRIBUTES];
  for (int i = 0; i < N_ATTRIBUTES; i++) {
    values[i] = attribute(x, i);
    if (values[i] == R_NilValue) values[i] = attribute(y, i);
  }
  SEXP mine = attribute(x, LABELS), theirs = attribute(y, LABELS);
  values[LABELS] = PROTECT(merge(mine, theirs));
  values[STORAGE] = PROTECT(Rf_mkString(STORAGES[wide]));
  int found = values[LABELS] != R_NilValue || (mine == R_NilValue && theirs == R_NilValue);
  // A set's name stays only with its own labels. y's, where x has labels
  // under no name, is left to the R code.
  if (attribute(x, LABEL_SET) != R_NilValue) {
    if (values[LABELS] != mine) values[LABEL_SET] = R_NilValue;
  } else if (values[LABEL_SET] != R_NilValue && mine != R_NilValue) {
    found = 0;
  }
  SEXP out = found ? set_attributes(Rf_allocVector(REALSXP, 0), values) : R_NilValue;
  UNPROTECT(2);
  return out;
}

// Whether a float column holds each number of x exactly (fits_storage()):
// 2^127 and up are float's missing codes.
static int all_floats(SEXP x) {
  const double *v = REAL_RO(x);
  for (R_xlen_t i = 0, n = XLENGTH(x); i < n; i++) {
    if (!ISNAN(v[i]) && (fabs(v[i]) >= 0x1p127 || (double) (float) v[i] != v[i])) return 0;
  }
  return 1;
}

// vec_cast(x, to), when `to` labels every code x labels and its storage
// holds x's numbers: x itself when it is of the type already, else a copy
// that is. A copy of 64 or more values is left to R, whose copy shares
// x's data (restore() in dta_num.R): this then gives an empty column.
// Every column of every file is held until all are combined.
SEXP dtatools_cast(SEXP x, SEXP to) {
  if (TYPEOF(x) != REALSXP) return R_NilValue;
  SEXP mine = attribute(x, LABELS), theirs = attribute(to, LABELS);
  if (mine != R_NilValue) {
    SEXP both = theirs == R_NilValue ? R_NilValue : merge(theirs, mine);
    if (both == R_NilValue || both != theirs) return R_NilValue;
  }
  int storage = storage_of(to);
  if (storage < 0 || (storage == FLOAT && !all_floats(x))) return R_NilValue;
  SEXP type = PROTECT(dtatools_restore(Rf_allocVector(REALSXP, 0), to)), now = PROTECT(attributes_of(x));
  int same = same_bits(now, type);
  R_xlen_t n = XLENGTH(x);
  if (same || n >= 64) {
    UNPROTECT(2);
    return same ? x : type;
  }
  SEXP out = PROTECT(Rf_allocVector(REALSXP, n));
  if (n) memcpy(REAL(out), REAL_RO(x), n * sizeof(double));
  out = dtatools_restore(out, to);
  UNPROTECT(3);
  return out;
}
