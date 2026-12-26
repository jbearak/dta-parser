// The C side of dtaparser's bridge to Rust, and the C functions dtatools
// calls through R_GetCCallable (see the end of this file).
//
// R reports errors by jumping (longjmp) up the stack, which must never
// pass through Rust frames. So Rust calls R only through the shims here:
// each runs its R calls under R_UnwindProtect, catches a jump, and
// returns 1 instead, leaving the error in `token`. Rust then returns
// normally, dropping what it holds, and the entry points below resume
// the error with R_ContinueUnwind. Errors of our own come back as a
// message and are raised with Rf_error, also after Rust has returned.

#include <setjmp.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>
#include <R_ext/Rdynload.h>

static SEXP token;

// A jump that does not save or restore the signal mask: setjmp does on
// macOS, a system call each time, and the shims below run thousands of
// times in one read of a wide file.
#ifdef _WIN32
typedef jmp_buf shim_jmp_buf;
#define SHIM_SETJMP(jb) setjmp(jb)
#define SHIM_LONGJMP(jb) longjmp(jb, 1)
#else
typedef sigjmp_buf shim_jmp_buf;
#define SHIM_SETJMP(jb) sigsetjmp(jb, 0)
#define SHIM_LONGJMP(jb) siglongjmp(jb, 1)
#endif

static void on_jump(void *jb, Rboolean jump) {
  if (jump) SHIM_LONGJMP(*(shim_jmp_buf *) jb);
}

// Run fn(data); 0 if it returned, 1 if it raised an R error.
static int try_r(SEXP (*fn)(void *), void *data, SEXP *out) {
  shim_jmp_buf jb;
  if (SHIM_SETJMP(jb)) return 1;
  SEXP result = R_UnwindProtect(fn, data, on_jump, &jb, token);
  if (out) *out = result;
  return 0;
}

// Allocate a vector and store it as element i of the list parent.
struct alloc_elt { SEXP parent; R_xlen_t i; SEXPTYPE type; R_xlen_t n; };

static SEXP do_alloc_elt(void *p) {
  struct alloc_elt *a = p;
  return SET_VECTOR_ELT(a->parent, a->i, Rf_allocVector(a->type, a->n));
}

int dtaparser_alloc_elt(SEXP parent, R_xlen_t i, int type, R_xlen_t n, SEXP *out) {
  struct alloc_elt a = {parent, i, (SEXPTYPE) type, n};
  return try_r(do_alloc_elt, &a, out);
}

// Allocate a vector and attach it to x as attribute `name`.
struct alloc_attr { SEXP x; const char *name; SEXPTYPE type; R_xlen_t n; };

static SEXP do_alloc_attr(void *p) {
  struct alloc_attr *a = p;
  SEXP value = PROTECT(Rf_allocVector(a->type, a->n));
  Rf_setAttrib(a->x, Rf_install(a->name), value);
  UNPROTECT(1);
  return value;
}

int dtaparser_alloc_attr(SEXP x, const char *name, int type, R_xlen_t n, SEXP *out) {
  struct alloc_attr a = {x, name, (SEXPTYPE) type, n};
  return try_r(do_alloc_attr, &a, out);
}

// Set attribute `name` of x to value, which is already reachable (an
// attribute of another column), so that columns share it.
struct set_attr { SEXP x; const char *name; SEXP value; };

static SEXP do_set_attr(void *p) {
  struct set_attr *a = p;
  Rf_setAttrib(a->x, Rf_install(a->name), a->value);
  return R_NilValue;
}

int dtaparser_set_attr(SEXP x, const char *name, SEXP value) {
  struct set_attr a = {x, name, value};
  return try_r(do_set_attr, &a, NULL);
}

// A new packed string column (strings.c), stored as element i of parent.
SEXP dtaparser_new_packed(SEXP parent, R_xlen_t i, R_xlen_t nbytes, R_xlen_t n, R_xlen_t rows, int has_na,
                         SEXP *bytes, SEXP *ends, SEXP *codes);

struct packed { SEXP parent; R_xlen_t i, nbytes, n, rows; int has_na; SEXP *bytes, *ends, *codes; };

static SEXP do_packed(void *p) {
  struct packed *a = p;
  return dtaparser_new_packed(a->parent, a->i, a->nbytes, a->n, a->rows, a->has_na, a->bytes, a->ends, a->codes);
}

int dtaparser_packed_elt(SEXP parent, R_xlen_t i, R_xlen_t nbytes, R_xlen_t n, R_xlen_t rows, int has_na, SEXP *out,
                        SEXP *bytes, SEXP *ends, SEXP *codes) {
  struct packed a = {parent, i, nbytes, n, rows, has_na, bytes, ends, codes};
  return try_r(do_packed, &a, out);
}

// Set x[first + i] to the UTF-8 string bytes[ends[i-1]..ends[i]], for i
// in 0..n. R cannot hold a NUL in a string; one makes this an R error.
struct set_strings { SEXP x; R_xlen_t first; const char *bytes; const size_t *ends; R_xlen_t n; };

static SEXP do_set_strings(void *p) {
  struct set_strings *a = p;
  size_t from = 0;
  for (R_xlen_t i = 0; i < a->n; i++) {
    size_t to = a->ends[i];
    SET_STRING_ELT(a->x, a->first + i, Rf_mkCharLenCE(a->bytes + from, (int) (to - from), CE_UTF8));
    from = to;
  }
  return R_NilValue;
}

int dtaparser_set_strings(SEXP x, R_xlen_t first, const char *bytes, const size_t *ends, R_xlen_t n) {
  struct set_strings a = {x, first, bytes, ends, n};
  return try_r(do_set_strings, &a, NULL);
}

// As set_strings, with NA_STRING where missing[i] is nonzero (the
// value's bytes are then empty).
struct set_strings_na { SEXP x; R_xlen_t first; const char *bytes; const size_t *ends; const unsigned char *missing; R_xlen_t n; };

static SEXP do_set_strings_na(void *p) {
  struct set_strings_na *a = p;
  size_t from = 0;
  for (R_xlen_t i = 0; i < a->n; i++) {
    size_t to = a->ends[i];
    SET_STRING_ELT(a->x, a->first + i,
                   a->missing[i] ? NA_STRING : Rf_mkCharLenCE(a->bytes + from, (int) (to - from), CE_UTF8));
    from = to;
  }
  return R_NilValue;
}

int dtaparser_set_strings_na(SEXP x, R_xlen_t first, const char *bytes, const size_t *ends, const unsigned char *missing,
                             R_xlen_t n) {
  struct set_strings_na a = {x, first, bytes, ends, missing, n};
  return try_r(do_set_strings_na, &a, NULL);
}

// Set elements first..first+n of the list x to raw vectors of
// bytes[ends[i-1]..ends[i]], or NULL where missing[i] is nonzero.
static SEXP do_set_raws(void *p) {
  struct set_strings_na *a = p;
  size_t from = 0;
  for (R_xlen_t i = 0; i < a->n; i++) {
    size_t to = a->ends[i];
    if (!a->missing[i]) {
      SEXP r = SET_VECTOR_ELT(a->x, a->first + i, Rf_allocVector(RAWSXP, (R_xlen_t) (to - from)));
      if (to > from) memcpy(RAW(r), a->bytes + from, to - from);
    }
    from = to;
  }
  return R_NilValue;
}

int dtaparser_set_raws(SEXP x, R_xlen_t first, const char *bytes, const size_t *ends, const unsigned char *missing,
                       R_xlen_t n) {
  struct set_strings_na a = {x, first, bytes, ends, missing, n};
  return try_r(do_set_raws, &a, NULL);
}

// Whether the user has pressed Ctrl-C. R_ToplevelExec stops the
// interrupt's jump at its own frame.
static void check_interrupt(void *unused) {
  (void) unused;
  R_CheckUserInterrupt();
}

int dtaparser_interrupted(void) {
  return R_ToplevelExec(check_interrupt, NULL) == FALSE;
}

// Implemented in Rust: each fills element 0 of `holder` and returns 0,
// 1 with a message in err, or 2 when an R error is waiting in `token`.
int dtaparser_meta(const char *path, const char *encoding, SEXP holder, char *err, size_t err_len);
int dtaparser_read(const char *path, const int *cols, R_xlen_t ncols, double skip, double n_max, const char *encoding,
                   int mode, int threads, SEXP holder, char *err, size_t err_len);
int dtaparser_write(const char *path, SEXP spec, int threads, char *err, size_t err_len);

// Threads for a read or write: options(dtaparser.threads) when set to a
// positive number, else 0 (the core's default, or DTA_THREADS). When
// _R_CHECK_LIMIT_CORES_ is set (R CMD check), at most 2.
static int threads_option(void) {
  SEXP opt = Rf_GetOption1(Rf_install("dtaparser.threads"));
  int n = 0;
  if (opt != R_NilValue && (Rf_isInteger(opt) || Rf_isReal(opt)) && XLENGTH(opt) == 1) {
    double v = Rf_asReal(opt);
    if (!ISNAN(v) && v >= 1) n = v > 1024 ? 1024 : (int) v;
  }
  const char *limit = getenv("_R_CHECK_LIMIT_CORES_");
  if (limit && *limit && strcmp(limit, "false") != 0 && strcmp(limit, "FALSE") != 0 && (n == 0 || n > 2)) n = 2;
  return n;
}

// One string: the rest of a longer vector would be ignored.
static const char *string_arg(SEXP x, const char *what) {
  if (!Rf_isString(x) || XLENGTH(x) != 1 || STRING_ELT(x, 0) == NA_STRING) Rf_error("%s must be one string", what);
  return Rf_translateCharUTF8(STRING_ELT(x, 0));
}

static const char *encoding_arg(SEXP x) {
  if (Rf_isNull(x)) return NULL;
  return string_arg(x, "encoding");
}

// A path as the file system takes it: native bytes on Unix, where a
// conversion to UTF-8 would name another file (lib.rs, c_path); UTF-8 on
// Windows, where Rust converts it to UTF-16.
static const char *path_arg(SEXP x) {
  string_arg(x, "file");
  SEXP s = STRING_ELT(x, 0);
#ifdef _WIN32
  return Rf_translateCharUTF8(s);
#else
  const char *p = Rf_translateChar(s);
  // A marked path the locale cannot spell comes back with <U+00E9> and
  // the like in its place, which names another file: refuse it.
  if (Rf_getCharCE(s) != CE_NATIVE && strcmp(p, CHAR(s)) != 0) {
    SEXP back = PROTECT(Rf_mkCharCE(p, CE_NATIVE));
    int same = strcmp(Rf_translateCharUTF8(back), Rf_translateCharUTF8(s)) == 0;
    UNPROTECT(1);
    if (!same) Rf_error("the file's path cannot be written in this locale's encoding");
  }
  return p;
#endif
}

static SEXP do_nothing(void *unused) {
  (void) unused;
  return R_NilValue;
}

static SEXP finish(int status, SEXP holder, const char *err) {
  if (status == 2) R_ContinueUnwind(token);
  // R keeps the last result of R_UnwindProtect in the token: here the last
  // column allocated, which would live on, with every string made from it,
  // until the next read. Leave it R_NilValue instead.
  try_r(do_nothing, NULL, NULL);
  if (status == 1) Rf_error("%s", err);
  SEXP out = VECTOR_ELT(holder, 0);
  UNPROTECT(1);
  return out;
}

// meta, read and dtaparser_dictionary are .Call routines and also
// dtatools' callables; their errors leave by R's jumps through C frames.
static SEXP meta(SEXP path, SEXP encoding) {
  const char *p = path_arg(path);
  const char *enc = encoding_arg(encoding);
  SEXP holder = PROTECT(Rf_allocVector(VECSXP, 1));
  char err[1024] = "";
  return finish(dtaparser_meta(p, enc, holder, err, sizeof err), holder, err);
}

// mode: 0 plain R types, 1 dtatools' dta_num columns, 2 plain with dates
// converted (Mode in lib.rs).
static SEXP read(SEXP path, SEXP cols, SEXP skip, SEXP n_max, SEXP encoding, SEXP mode) {
  const char *p = path_arg(path);
  const char *enc = encoding_arg(encoding);
  if (TYPEOF(cols) != INTSXP) Rf_error("column indices must be integers");
  double s = Rf_asReal(skip), n = Rf_asReal(n_max);
  if (ISNAN(s) || s < 0 || ISNAN(n) || n < 0) Rf_error("skip and n_max must be numbers >= 0");
  int m = Rf_asInteger(mode);
  SEXP holder = PROTECT(Rf_allocVector(VECSXP, 1));
  char err[1024] = "";
  return finish(dtaparser_read(p, INTEGER(cols), XLENGTH(cols), s, n, enc, m, threads_option(), holder, err, sizeof err), holder, err);
}

// ALTREP vectors (compact sequences, deferred strings) build their data
// when it is first touched, which can allocate and so raise an R error.
// Touch everything here, before Rust borrows it; the data then stays.
static void materialize(SEXP x) {
  switch (TYPEOF(x)) {
  case REALSXP: (void) REAL(x); break;
  case INTSXP: (void) INTEGER(x); break;
  case LGLSXP: (void) LOGICAL(x); break;
  case STRSXP: (void) STRING_PTR_RO(x); break;
  case VECSXP:
    for (R_xlen_t i = 0; i < XLENGTH(x); i++) materialize(VECTOR_ELT(x, i));
    break;
  default: break;
  }
}

int dtaparser_packed_parts(SEXP x, SEXP *bytes, SEXP *ends, SEXP *codes);

static SEXP write(SEXP path, SEXP spec) {
  const char *p = path_arg(path);
  if (TYPEOF(spec) != VECSXP || XLENGTH(spec) < 1 || TYPEOF(VECTOR_ELT(spec, 0)) != VECSXP)
    Rf_error("internal: the write spec must be a list starting with the columns");
  // Data columns that are packed stay packed: Rust reads their text
  // (lib.rs, dtaparser_write). Everything else, including a packed
  // vector anywhere outside spec[[1]], is materialised as before.
  SEXP columns = VECTOR_ELT(spec, 0), unused;
  for (R_xlen_t i = 0; i < XLENGTH(columns); i++) {
    SEXP col = VECTOR_ELT(columns, i);
    if (dtaparser_packed_parts(col, &unused, &unused, &unused) == 0) materialize(col);
  }
  for (R_xlen_t i = 1; i < XLENGTH(spec); i++) materialize(VECTOR_ELT(spec, i));
  char err[1024] = "";
  int status = dtaparser_write(p, spec, threads_option(), err, sizeof err);
  if (status == 2) R_ContinueUnwind(token);
  if (status == 1) Rf_error("%s", err);
  return R_NilValue;
}

// The letter of a tagged NA for .a to .z, or 0: R's NA (low word 1954)
// with a letter in bits 32 to 39, as lib.rs writes them.
static char letter_of(double x) {
  if (!ISNAN(x)) return 0;
  uint64_t bits;
  memcpy(&bits, &x, sizeof bits);
  unsigned tag = (unsigned) ((bits >> 32) & 0xff);
  return (uint32_t) bits == 1954 && tag >= 'a' && tag <= 'z' ? (char) tag : 0;
}

// Whether a double vector holds a tagged NA for .a to .z.
static SEXP has_letters(SEXP x) {
  if (TYPEOF(x) != REALSXP) return Rf_ScalarLogical(FALSE);
  const double *p = REAL_RO(x);
  for (R_xlen_t i = 0, n = XLENGTH(x); i < n; i++) {
    if (letter_of(p[i])) return Rf_ScalarLogical(TRUE);
  }
  return Rf_ScalarLogical(FALSE);
}

// Whether an integer vector holds a value above `limit`. NA, INT_MIN,
// never does. save_dta's check, without the copy unclass() makes of a
// labelled column or the vctrs dispatch of `>` on one.
static SEXP int_past(SEXP x, SEXP limit) {
  if (TYPEOF(x) != INTSXP) Rf_error("int_past: x must be an integer vector");
  int lim = Rf_asInteger(limit);
  const int *p = INTEGER_RO(x);
  for (R_xlen_t i = 0, n = XLENGTH(x); i < n; i++) {
    if (p[i] > lim) return Rf_ScalarLogical(TRUE);
  }
  return Rf_ScalarLogical(FALSE);
}

// The letter of each element of a double vector ("a" to "z"), NA where
// it is a number or a plain NA. Names are left to the R caller.
static SEXP na_tag(SEXP x) {
  if (TYPEOF(x) != REALSXP) Rf_error("na_tag: x must be a double vector");
  R_xlen_t n = XLENGTH(x);
  const double *p = REAL_RO(x);
  SEXP out = PROTECT(Rf_allocVector(STRSXP, n));
  SEXP letters = PROTECT(Rf_allocVector(STRSXP, 26));
  for (int i = 0; i < 26; i++) {
    char c = (char) ('a' + i);
    SET_STRING_ELT(letters, i, Rf_mkCharLen(&c, 1));
  }
  for (R_xlen_t i = 0; i < n; i++) {
    char c = letter_of(p[i]);
    SET_STRING_ELT(out, i, c ? STRING_ELT(letters, c - 'a') : NA_STRING);
  }
  UNPROTECT(2);
  return out;
}

// Each element's place in Stata's missing-value order, as a plain
// integer vector: 0 for a number, 1 for `.` (NA or any other NaN), 2 to
// 27 for .a to .z. The letter is read before the NaN test, as a tagged
// NA is a NaN. An integer or logical vector holds no letter.
static SEXP missing_rank(SEXP x) {
  R_xlen_t n = XLENGTH(x);
  SEXP out = PROTECT(Rf_allocVector(INTSXP, n));
  int *o = INTEGER(out);
  switch (TYPEOF(x)) {
  case REALSXP: {
    const double *p = REAL_RO(x);
    for (R_xlen_t i = 0; i < n; i++) {
      char c = letter_of(p[i]);
      o[i] = c ? c - 'a' + 2 : ISNAN(p[i]);
    }
    break;
  }
  case INTSXP: {
    const int *p = INTEGER_RO(x);
    for (R_xlen_t i = 0; i < n; i++) o[i] = p[i] == NA_INTEGER;
    break;
  }
  case LGLSXP: {
    const int *p = LOGICAL_RO(x);
    for (R_xlen_t i = 0; i < n; i++) o[i] = p[i] == NA_LOGICAL;
    break;
  }
  default:
    Rf_error("missing_rank: x must be a double, integer or logical vector");
  }
  UNPROTECT(1);
  return out;
}

// Where code a comes beside code b in a set of value labels: numbers
// ascending, then .a to .z (in_code_order in labelled.R). 0 for one code.
static int code_order(double a, double b) {
  char x = letter_of(a), y = letter_of(b);
  if (x || y) return x - y;
  return (a > b) - (a < b);
}

// Whether a set of value labels is as read_dta and with_labels make it:
// doubles with a text each, in code order, no code twice, no plain NA.
static int in_code_order(SEXP labels, SEXP text) {
  R_xlen_t n = XLENGTH(labels);
  if (TYPEOF(text) != STRSXP || XLENGTH(text) != n) return 0;
  const double *p = REAL_RO(labels);
  for (R_xlen_t i = 0; i < n; i++) {
    if (ISNAN(p[i]) && !letter_of(p[i])) return 0;
    if (i > 0 && code_order(p[i - 1], p[i]) >= 0) return 0;
  }
  return 1;
}

// `out` with x's attributes. On an empty `out` this compares or copies a
// column's attributes without touching its values.
static SEXP with_attributes_of(SEXP out, SEXP x) {
  PROTECT(out);
  SHALLOW_DUPLICATE_ATTRIB(out, x);
  UNPROTECT(1);
  return out;
}

// Equal to the bit, attributes in the same order.
static int same_bits(SEXP x, SEXP y) {
  return R_compute_identical(x, y, 1 | 2 | 4);  // IDENT_NUM_AS_BITS, IDENT_NA_AS_BITS, IDENT_ATTR_BY_ORDER
}

// The union of two sets of value labels in code order: `a` itself when b
// adds no code to it. NULL when the R code must find it, or its error: a
// set that is empty or out of order, a code with another text in b (or
// the same in another encoding), an `a` with attributes besides names,
// which the union drops.
static SEXP union_labels(SEXP a, SEXP b) {
  if (TYPEOF(a) != REALSXP || TYPEOF(b) != REALSXP || XLENGTH(a) == 0 || XLENGTH(b) == 0) return R_NilValue;
  SEXP atext = PROTECT(Rf_getAttrib(a, R_NamesSymbol)), btext = PROTECT(Rf_getAttrib(b, R_NamesSymbol));
  if (!in_code_order(a, atext) || (a != b && !in_code_order(b, btext))) {
    UNPROTECT(2);
    return R_NilValue;
  }
  R_xlen_t n = XLENGTH(a), m = XLENGTH(b), i = 0, j = 0, added = 0;
  const double *p = REAL_RO(a), *q = REAL_RO(b);
  while (a != b && j < m) {
    int c = i < n ? code_order(p[i], q[j]) : 1;
    // R keeps one copy of each string, so equal texts are one pointer.
    if (c == 0 && STRING_ELT(atext, i) != STRING_ELT(btext, j)) {
      UNPROTECT(2);
      return R_NilValue;
    }
    added += c > 0;
    i += c <= 0;
    j += c >= 0;
  }
  if (added == 0) {
    SEXP plain = PROTECT(Rf_allocVector(REALSXP, 0)), rest = PROTECT(with_attributes_of(Rf_allocVector(REALSXP, 0), a));
    Rf_setAttrib(rest, R_NamesSymbol, R_NilValue);
    SEXP out = same_bits(rest, plain) ? a : R_NilValue;
    UNPROTECT(4);
    return out;
  }
  SEXP out = PROTECT(Rf_allocVector(REALSXP, n + added)), text = PROTECT(Rf_allocVector(STRSXP, n + added));
  double *o = REAL(out);
  i = j = 0;
  for (R_xlen_t k = 0; k < n + added; k++) {
    int c = i == n ? 1 : j == m ? -1 : code_order(p[i], q[j]);
    o[k] = c <= 0 ? p[i] : q[j];
    SET_STRING_ELT(text, k, c <= 0 ? STRING_ELT(atext, i) : STRING_ELT(btext, j));
    i += c <= 0;
    j += c >= 0;
  }
  Rf_setAttrib(out, R_NamesSymbol, text);
  UNPROTECT(4);
  return out;
}

// An empty dtaparser_labelled with these labels, and the variable label
// and display format of x, or of y where x has none; as new_labelled()
// in labelled.R makes it, attributes in its order.
static SEXP empty_labelled(SEXPTYPE type, SEXP labels, SEXP x, SEXP y) {
  static const char *const names[] = {"label", "format"};
  PROTECT(labels);
  SEXP out = PROTECT(Rf_allocVector(type, 0));
  Rf_setAttrib(out, Rf_install("labels"), labels);
  for (int i = 0; i < 2; i++) {
    SEXP name = Rf_install(names[i]), value = Rf_getAttrib(x, name);
    if (value == R_NilValue) value = Rf_getAttrib(y, name);
    if (value != R_NilValue) Rf_setAttrib(out, name, value);
  }
  SEXP class = PROTECT(Rf_allocVector(STRSXP, 2));
  SET_STRING_ELT(class, 0, Rf_mkChar("dtaparser_labelled"));
  SET_STRING_ELT(class, 1, Rf_mkChar("vctrs_vctr"));
  Rf_setAttrib(out, R_ClassSymbol, class);
  UNPROTECT(3);
  return out;
}

static int is_codes(SEXP x) {
  return TYPEOF(x) == INTSXP || TYPEOF(x) == REALSXP;
}

// The three functions below are the usual cases of dtaparser_labelled's
// vctrs methods (labelled.R), which run once or more for each column of
// each file combined. Each gives what the method's R code gives, or NULL
// for that code to run.

// vec_ptype(x): no values, all attributes.
static SEXP labelled_ptype(SEXP x) {
  if (XLENGTH(x) == 0) return x;
  if (!is_codes(x) || Rf_getAttrib(x, R_NamesSymbol) != R_NilValue || Rf_getAttrib(x, R_DimSymbol) != R_NilValue)
    return R_NilValue;
  return with_attributes_of(Rf_allocVector(TYPEOF(x), 0), x);
}

// vec_ptype2(x, y): the type that holds both.
static SEXP labelled_ptype2(SEXP x, SEXP y) {
  if (!is_codes(x) || !is_codes(y)) return R_NilValue;
  SEXP name = Rf_install("labels");
  SEXP labels = PROTECT(union_labels(Rf_getAttrib(x, name), Rf_getAttrib(y, name)));
  SEXPTYPE type = TYPEOF(x) == INTSXP && TYPEOF(y) == INTSXP ? INTSXP : REALSXP;
  SEXP out = labels == R_NilValue ? R_NilValue : empty_labelled(type, labels, x, y);
  UNPROTECT(1);
  return out;
}

// vec_cast(x, to), when `to` labels every code x labels: x itself when it
// is of the type already, else a copy that is. When only the attributes
// of 64 or more values differ, this gives an empty column with those to
// set, as R does that without copying the data and C code cannot. Every
// column of every file is held until all are combined.
static SEXP labelled_cast(SEXP x, SEXP to) {
  if (!is_codes(x) || !is_codes(to) || (TYPEOF(x) == REALSXP && TYPEOF(to) == INTSXP)) return R_NilValue;
  SEXP name = Rf_install("labels"), labels = Rf_getAttrib(to, name);
  SEXP both = PROTECT(union_labels(labels, Rf_getAttrib(x, name)));
  UNPROTECT(1);  // only compared below; `labels` is held by `to`
  if (both == R_NilValue || both != labels) return R_NilValue;
  SEXP type = PROTECT(empty_labelled(TYPEOF(to), labels, to, to));
  R_xlen_t n = XLENGTH(x);
  if (TYPEOF(x) == TYPEOF(to)) {
    SEXP mine = PROTECT(with_attributes_of(Rf_allocVector(TYPEOF(x), 0), x));
    int same = same_bits(mine, type);
    UNPROTECT(1);
    if (same || n >= 64) {
      UNPROTECT(1);
      return same ? x : type;
    }
  }
  SEXP out = PROTECT(Rf_allocVector(TYPEOF(to), n));
  if (TYPEOF(to) == INTSXP) {
    if (n) memcpy(INTEGER(out), INTEGER_RO(x), n * sizeof(int));
  } else if (TYPEOF(x) == REALSXP) {
    if (n) memcpy(REAL(out), REAL_RO(x), n * sizeof(double));
  } else {
    const int *p = INTEGER_RO(x);
    double *o = REAL(out);
    for (R_xlen_t i = 0; i < n; i++) o[i] = p[i] == NA_INTEGER ? NA_REAL : p[i];
  }
  with_attributes_of(out, type);
  UNPROTECT(2);
  return out;
}

SEXP dtaparser_packed_state(SEXP x);
SEXP dtaparser_dictionary(SEXP x);
void dtaparser_init_packed(DllInfo *dll);

static const R_CallMethodDef routines[] = {
  {"dta_packed_state", (DL_FUNC) &dtaparser_packed_state, 1},
  {"dta_dictionary", (DL_FUNC) &dtaparser_dictionary, 1},
  {"dta_meta", (DL_FUNC) &meta, 2},
  {"dta_read", (DL_FUNC) &read, 6},
  {"dta_write", (DL_FUNC) &write, 2},
  {"dta_has_letters", (DL_FUNC) &has_letters, 1},
  {"dta_int_past", (DL_FUNC) &int_past, 2},
  {"dta_na_tag", (DL_FUNC) &na_tag, 1},
  {"dta_missing_rank", (DL_FUNC) &missing_rank, 1},
  {"dta_labelled_ptype", (DL_FUNC) &labelled_ptype, 1},
  {"dta_labelled_ptype2", (DL_FUNC) &labelled_ptype2, 2},
  {"dta_labelled_cast", (DL_FUNC) &labelled_cast, 2},
  {NULL, NULL, 0}
};

// dtatools (and datakit, while it was here) refuse to run against a dtaparser whose number
// differs from the one they were built for. Bump it when a callable
// changes. 2: dtaparser_write went (dtatools calls save_dta) and
// dtaparser_fixed_width came (datakit's read_fixed_width). 3:
// dtaparser_parquet_read, dtaparser_parquet_write and
// dtaparser_parquet_info came (datakit's Parquet functions), and packed
// columns may hold NA. dtaparser_fixed_width went after 3.1.0 without a
// new number (datparser reads fixed-width files, ADR 0039): no package
// of the same release fetches it, and a datakit 3.1.0 that does fails to
// link and reports the mismatch as if the number differed. 4:
// dtaparser_parquet_read_arrow, dtaparser_dta_read_arrow,
// dtaparser_parquet_write_arrow, dtaparser_dta_write_arrow and
// dtaparser_fixed_width_dta came (datakit's polars functions, plan 0025).
// 5: they went again, with datakit's polars functions. 6:
// dtaparser_parquet_read, dtaparser_parquet_write and
// dtaparser_parquet_info went, with datakit (ADR 0049).
static int abi(void) {
  return 6;
}

void R_init_dtaparser(DllInfo *dll) {
  token = R_MakeUnwindCont();
  R_PreserveObject(token);
  dtaparser_init_packed(dll);
  R_RegisterCCallable("dtaparser", "dtaparser_abi", (DL_FUNC) &abi);
  R_RegisterCCallable("dtaparser", "dtaparser_meta", (DL_FUNC) &meta);
  R_RegisterCCallable("dtaparser", "dtaparser_read", (DL_FUNC) &read);
  R_RegisterCCallable("dtaparser", "dtaparser_dictionary", (DL_FUNC) &dtaparser_dictionary);
  R_registerRoutines(dll, NULL, routines, NULL, NULL);
  R_useDynamicSymbols(dll, FALSE);
  R_forceSymbols(dll, TRUE);
}
