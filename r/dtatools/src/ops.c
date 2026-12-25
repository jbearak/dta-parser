// The operators of dta_num (Ops.dta_num in R/dta_num.R) on plain operands,
// in one pass with no copy but the result. Each function gives what that R
// code gives, bit for bit, or NULL for it to run, and raise any error.

#include <math.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>

void dtatools_fill_keys(const double *v, double *out, R_xlen_t n, int keep_na);

enum op { ADD, SUBTRACT, MULTIPLY, DIVIDE, AND, OR, EQ, NE, LT, LE, GT, GE, N_OPS };
static const char *const OPS[N_OPS] = {"+", "-", "*", "/", "&", "|", "==", "!=", "<", "<=", ">", ">="};
// The comparison with its operands changed over.
static const enum op MIRROR[N_OPS] = {[EQ] = EQ, [NE] = NE, [LT] = GT, [LE] = GE, [GT] = LT, [GE] = LE};

// An operand is read as doubles, BLOCK values at a time: a double vector's
// where they are, integers' and logicals' (R holds both as ints) from
// `block`, and a single value from `block`, filled with it once.
#define BLOCK 512
typedef struct {
  int single;
  const double *doubles;
  const int *ints;
  double block[BLOCK];
} operand;

// A dta_num, or numbers or logicals of no class; and no names, dims or
// time series, which R's operators copy or check.
static int is_plain(SEXP x) {
  int type = TYPEOF(x);
  if (Rf_isObject(x)) {
    SEXP class = Rf_getAttrib(x, R_ClassSymbol);
    if (type != REALSXP || TYPEOF(class) != STRSXP || XLENGTH(class) != 1 ||
        strcmp(CHAR(STRING_ELT(class, 0)), "dta_num") != 0) return 0;
  } else if (type != REALSXP && type != INTSXP && type != LGLSXP) {
    return 0;
  }
  return Rf_getAttrib(x, R_NamesSymbol) == R_NilValue && Rf_getAttrib(x, R_DimSymbol) == R_NilValue &&
    Rf_getAttrib(x, R_TspSymbol) == R_NilValue;
}

static double number(int v) { return v == NA_INTEGER ? NA_REAL : v; }

// x, for a result of n values.
static void start(operand *a, SEXP x, R_xlen_t n) {
  a->single = XLENGTH(x) == 1;
  a->doubles = TYPEOF(x) == REALSXP ? REAL_RO(x) : NULL;
  a->ints = TYPEOF(x) == INTSXP ? INTEGER_RO(x) : TYPEOF(x) == LGLSXP ? LOGICAL_RO(x) : NULL;
  if (a->single) {
    double v = a->doubles ? a->doubles[0] : number(a->ints[0]);
    for (int j = 0; j < BLOCK && j < n; j++) a->block[j] = v;
  }
}

static const double *next(operand *a, R_xlen_t i, int m) {
  if (a->single) return a->block;
  if (a->doubles) return a->doubles + i;
  for (int j = 0; j < m; j++) a->block[j] = number(a->ints[i + j]);
  return a->block;
}

#define EACH(value) for (int j = 0; j < m; j++) out[j] = value

// Every NaN or Inf is `.`. It is set, not left to come out of the
// operation, since processors differ in the bits of the NaN they give.
#define EACH_HELD(value) for (int j = 0; j < m; j++) { double r = value; out[j] = isfinite(r) ? r : na; }

static void arithmetic(enum op op, const double *a, const double *b, double *restrict out, int m) {
  const double na = NA_REAL;
  switch (op) {
  case ADD: EACH_HELD(a[j] + b[j]); break;
  case SUBTRACT: EACH_HELD(a[j] - b[j]); break;
  case MULTIPLY: EACH_HELD(a[j] * b[j]); break;
  default: EACH_HELD(a[j] / b[j]);
  }
}

// A value is true when it is nonzero or missing.
static void logic(enum op op, const double *a, const double *b, int *out, int m) {
  if (op == AND) EACH(!(a[j] == 0) & !(b[j] == 0));
  else EACH(!(a[j] == 0) | !(b[j] == 0));
}

// Right for keys, and also where `a` is missing and `b` is a number below
// every key: all but !=, > and >=, so written, are false for a NaN.
static void compare(enum op op, const double *a, const double *b, int *out, int m) {
  switch (op) {
  case EQ: EACH(a[j] == b[j]); break;
  case NE: EACH(a[j] != b[j]); break;
  case LT: EACH(a[j] < b[j]); break;
  case LE: EACH(a[j] <= b[j]); break;
  case GT: EACH(!(a[j] <= b[j])); break;
  default: EACH(!(a[j] < b[j]));
  }
}

// Whether every value is a number below the key of `.`.
static int below_keys(const double *v, int m) {
  int above = 0;
  for (int j = 0; j < m; j++) above |= !(v[j] < 0x1p1023);
  return !above;
}

// x op y, each a plain vector as long as the result or of one value.
SEXP dtatools_ops(SEXP x, SEXP y, SEXP generic) {
  const char *name = CHAR(STRING_ELT(generic, 0));
  enum op op = ADD;
  while (op < N_OPS && strcmp(name, OPS[op]) != 0) op++;
  if (op == N_OPS || !is_plain(x) || !is_plain(y)) return R_NilValue;
  R_xlen_t nx = XLENGTH(x), ny = XLENGTH(y), n = nx > ny ? nx : ny;
  if (nx == 0 || ny == 0 || (nx != ny && nx != 1 && ny != 1)) return R_NilValue;
  if (op >= EQ && nx < ny) {  // the single value second
    SEXP first = x;
    x = y;
    y = first;
    op = MIRROR[op];
  }
  SEXP out = PROTECT(Rf_allocVector(op <= DIVIDE ? REALSXP : LGLSXP, n));
  double *numbers = op <= DIVIDE ? REAL(out) : NULL;
  int *logicals = op <= DIVIDE ? NULL : LOGICAL(out);
  operand a, b;
  start(&a, x, n);
  start(&b, y, n);
  for (R_xlen_t i = 0; i < n; i += BLOCK) {
    int m = n - i < BLOCK ? (int) (n - i) : BLOCK;
    const double *u = next(&a, i, m), *v = next(&b, i, m);
    if (op <= DIVIDE) {
      arithmetic(op, u, v, numbers + i, m);
    } else if (op <= OR) {
      logic(op, u, v, logicals + i, m);
    } else {
      if (!below_keys(v, b.single ? 1 : m)) {
        dtatools_fill_keys(u, a.block, m, 0);
        if (!b.single || i == 0) dtatools_fill_keys(v, b.block, m, 0);  // a single value's block keeps its keys
        u = a.block;
        v = b.block;
      }
      compare(op, u, v, logicals + i, m);
    }
  }
  if (op <= DIVIDE) {  // a new dta_num, as stata_number() makes it
    SEXP storage = PROTECT(Rf_mkString("double")), class = PROTECT(Rf_mkString("dta_num"));
    Rf_setAttrib(out, Rf_install("storage"), storage);
    Rf_setAttrib(out, R_ClassSymbol, class);
    UNPROTECT(2);
  }
  UNPROTECT(1);
  return out;
}

// Whether each double is a missing code.
SEXP dtatools_is_missing(SEXP x) {
  if (TYPEOF(x) != REALSXP) return R_NilValue;
  R_xlen_t n = XLENGTH(x);
  const double *v = REAL_RO(x);
  SEXP out = Rf_allocVector(LGLSXP, n);
  int *o = LOGICAL(out);
  for (R_xlen_t i = 0; i < n; i++) o[i] = ISNAN(v[i]);
  return out;
}
