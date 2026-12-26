// Packed string columns: read_dta's character vectors keep their text as
// the UTF-8 bytes read from the file and make R strings only when R asks
// for them. Making 10M distinct R strings costs seconds (each is hashed
// into R's global string cache and traced by its collector); a column
// most code only filters, slices or looks at the head of need not pay
// that at read time.
//
// A column is an ALTREP character vector in one of two states:
//
// - packed: data1 is list(text, codes, flags), and text is
//   list(bytes, ends, cache). bytes is a raw vector of text and ends a
//   double vector of each value's end offset. With codes R_NilValue they
//   hold every row's value; with codes an integer vector (0-based, one
//   per row) each row's value is the one its code names. The values are
//   then a dictionary, the distinct ones, so R makes one string per
//   distinct value, not per row; or the column is a subset of another,
//   whose text it shares, and some values may be no row's. A row whose
//   code is NA_INTEGER is NA (Stata strings are never NA, but the format
//   and a subset's index allow it). flags is a logical vector: whether
//   any code is NA, and whether the values are distinct.
//   cache is R_NilValue or a character vector with a slot per value in
//   bytes holding the strings made so far, and NA_STRING where none is
//   made yet. data2 is R_NilValue or that same cache, one step nearer.
// - made: data1 is R_NilValue and data2 holds every string; the column is
//   an ordinary character vector behind one indirection. It may hold NAs
//   assigned since.
//
// Copies of a packed column, and subsets that keep a good part of it,
// share its text, cache included, so a string made through one is made
// for all (ADR 0065). Nothing shared is ever changed but the cache, and
// that only by filling a slot with the one string it can hold; a column
// gets a vector of its own when it is made, before anything can be
// assigned into it.
//
// Written from R's R_ext/Altrep.h; R's deferred strings, vroom and arrow
// informed the design.

#include <limits.h>
#include <string.h>
#include <R.h>
#include <Rinternals.h>
#include <R_ext/Altrep.h>
#include <R_ext/Rdynload.h>

static R_altrep_class_t packed_class;

#define PACKED(x) (R_altrep_data1(x) != R_NilValue)
#define TEXT(x) VECTOR_ELT(R_altrep_data1(x), 0)
#define BYTES(x) VECTOR_ELT(TEXT(x), 0)
#define ENDS(x) VECTOR_ELT(TEXT(x), 1)
#define CACHE(x) VECTOR_ELT(TEXT(x), 2)
#define CODES(x) VECTOR_ELT(R_altrep_data1(x), 1)
#define HAS_NA(x) (LOGICAL(VECTOR_ELT(R_altrep_data1(x), 2))[0])
#define DISTINCT(x) (LOGICAL(VECTOR_ELT(R_altrep_data1(x), 2))[1])

static R_xlen_t packed_length(SEXP x) {
  if (!PACKED(x)) return XLENGTH(R_altrep_data2(x));
  return CODES(x) != R_NilValue ? XLENGTH(CODES(x)) : XLENGTH(ENDS(x));
}

// The cache, allocated on first use by any column sharing the text.
static SEXP cache_of(SEXP x) {
  SEXP cache = R_altrep_data2(x);
  if (cache != R_NilValue) return cache;
  cache = CACHE(x);
  if (cache == R_NilValue) {
    R_xlen_t n = XLENGTH(ENDS(x));
    cache = PROTECT(Rf_allocVector(STRSXP, n));
    for (R_xlen_t i = 0; i < n; i++) SET_STRING_ELT(cache, i, NA_STRING);
    SET_VECTOR_ELT(TEXT(x), 2, cache);
    UNPROTECT(1);
  }
  R_set_altrep_data2(x, cache);
  return cache;
}

// The string in slot i of a packed column, made and cached if need be.
static SEXP packed_make(SEXP x, SEXP cache, R_xlen_t i) {
  SEXP s = STRING_ELT(cache, i);
  if (s != NA_STRING) return s;
  SEXP text = TEXT(x);
  const double *ends = REAL(VECTOR_ELT(text, 1));
  R_xlen_t from = i == 0 ? 0 : (R_xlen_t) ends[i - 1];
  const char *bytes = (const char *) RAW(VECTOR_ELT(text, 0));
  // read_dta checked that each value fits an R string and holds no NUL.
  s = Rf_mkCharLenCE(bytes + from, (int) ((R_xlen_t) ends[i] - from), CE_UTF8);
  SET_STRING_ELT(cache, i, s);
  return s;
}

// Called once per element by code that walks a vector (nchar, is.na,
// paste), so each R API call saved here counts: the usual case, a string
// already made, reads data1, the codes and the cache once each.
static SEXP packed_elt(SEXP x, R_xlen_t i) {
  SEXP data = R_altrep_data1(x);
  SEXP cache = R_altrep_data2(x);
  if (data == R_NilValue) return STRING_ELT(cache, i);
  SEXP codes = VECTOR_ELT(data, 1);
  R_xlen_t slot = codes == R_NilValue ? i : ((const int *) DATAPTR_RO(codes))[i];
  if (slot == NA_INTEGER) return NA_STRING;
  if (cache != R_NilValue) {
    SEXP s = STRING_ELT(cache, slot);
    if (s != NA_STRING) return s;
  }
  return packed_make(x, cache_of(x), slot);
}

// Make every string, then let go of the packed text. The vector returned
// is this column's alone, as a caller may write through the pointer.
static void *packed_dataptr(SEXP x, Rboolean writeable) {
  (void) writeable;
  if (PACKED(x)) {
    // In row order: the strings then lie in memory in the order R's
    // collector visits them, which keeps every later collection cheap.
    SEXP cache = cache_of(x), codes = CODES(x);
    R_xlen_t n = packed_length(x);
    if (codes != R_NilValue) {
      // Only the strings some row has: a subset's text holds others.
      SEXP full = PROTECT(Rf_allocVector(STRSXP, n));
      const int *code = INTEGER(codes);
      for (R_xlen_t i = 0; i < n; i++)
        SET_STRING_ELT(full, i, code[i] == NA_INTEGER ? NA_STRING : packed_make(x, cache, code[i]));
      R_set_altrep_data2(x, full);
      UNPROTECT(1);
    } else {
      for (R_xlen_t i = 0; i < n; i++) packed_make(x, cache, i);
      // Another column may still use the cache: leave it that one.
      if (MAYBE_SHARED(R_altrep_data1(x)) || MAYBE_SHARED(TEXT(x)))
        R_set_altrep_data2(x, Rf_shallow_duplicate(cache));
    }
    R_set_altrep_data1(x, R_NilValue);
  }
  return (void *) STRING_PTR_RO(R_altrep_data2(x));
}

static const void *packed_dataptr_or_null(SEXP x) {
  return PACKED(x) ? NULL : STRING_PTR_RO(R_altrep_data2(x));
}

static void packed_set_elt(SEXP x, R_xlen_t i, SEXP v) {
  packed_dataptr(x, TRUE);
  SET_STRING_ELT(R_altrep_data2(x), i, v);
}

// A packed column holds NA only where a code is NA_INTEGER; once made, a
// NA may have been written through the data pointer, so make no promise.
static int packed_no_na(SEXP x) {
  return PACKED(x) && !HAS_NA(x);
}

// Whether a plain column's strings are all made, though it is packed.
static int all_made(SEXP x) {
  SEXP cache = CACHE(x);
  if (CODES(x) != R_NilValue || cache == R_NilValue) return 0;
  const SEXP *s = STRING_PTR_RO(cache);
  for (R_xlen_t i = 0, n = XLENGTH(cache); i < n; i++) if (s[i] == NA_STRING) return 0;
  return 1;
}

// A packed copy shares the packed text and the strings made from it; R
// copies the attributes. A column whose strings are all made, one by one
// or at once, is copied as a plain vector, which R reads several times
// faster: match() copies its arguments, then reads each element often.
static SEXP packed_duplicate(SEXP x, Rboolean deep) {
  (void) deep;
  if (!PACKED(x)) return NULL;
  if (all_made(x)) return Rf_shallow_duplicate(CACHE(x));
  return R_new_altrep(packed_class, R_altrep_data1(x), R_altrep_data2(x));
}

// Whether a subset of n of x's rows is worth giving codes, before its
// index is read: not when it keeps few rows (reading a column's text to
// decide would then cost more than the subset), nor when most of a plain
// column's strings are made, as copying pointers to them is as quick and
// leaves a plain vector.
static int may_share(SEXP x, R_xlen_t n) {
  R_xlen_t values = XLENGTH(ENDS(x));
  if (n < values / 8 || values > INT_MAX) return 0;
  SEXP cache = CACHE(x);
  if (DISTINCT(x) || cache == R_NilValue) return 1;
  const SEXP *s = STRING_PTR_RO(cache);
  R_xlen_t made = 0;
  for (R_xlen_t i = 0; i < values; i++) made += s[i] != NA_STRING;
  return made <= values / 2;
}

// The slot in bytes of the row that element i of an index names, or -1
// if the row is NA or past the last. The index is read as R's own
// subsetting reads it, after R has turned names, logicals and negative
// numbers into row numbers.
static inline R_xlen_t slot_at(const int *ints, const double *reals, R_xlen_t i, R_xlen_t rows, const int *codes) {
  double at = ints ? (double) ints[i] - 1 : reals[i] - 1;
  if (!(at > -1 && at < (double) rows)) return -1;
  R_xlen_t row = (R_xlen_t) at;
  return !codes ? row : codes[row] == NA_INTEGER ? -1 : codes[row];
}

// x[index]. A subset that keeps a good part of the column shares its text
// and makes no string: it is a code per row. The text then lives as long
// as the subset does, so it is shared only if it takes at most twice the
// memory of the strings kept; otherwise the subset is a plain vector of
// those strings, the only ones made (ADR 0065).
static SEXP packed_extract(SEXP x, SEXP index, SEXP call) {
  (void) call;
  if (!PACKED(x) || (TYPEOF(index) != INTSXP && TYPEOF(index) != REALSXP)) return NULL;
  const int *ints = TYPEOF(index) == INTSXP ? INTEGER_RO(index) : NULL;
  const double *reals = ints ? NULL : REAL_RO(index);
  const int *from = CODES(x) == R_NilValue ? NULL : INTEGER(CODES(x));
  R_xlen_t n = XLENGTH(index), rows = packed_length(x);

  if (may_share(x, n)) {
    R_xlen_t values = XLENGTH(ENDS(x));
    const double *ends = REAL(ENDS(x));
    SEXP data = PROTECT(Rf_allocVector(VECSXP, 3));
    SET_VECTOR_ELT(data, 0, TEXT(x));
    int *codes = INTEGER(SET_VECTOR_ELT(data, 1, Rf_allocVector(INTSXP, n)));
    int *flags = LOGICAL(SET_VECTOR_ELT(data, 2, Rf_allocVector(LGLSXP, 2)));
    flags[0] = 0;
    flags[1] = DISTINCT(x);
    SEXP kept = PROTECT(Rf_allocVector(RAWSXP, values));
    Rbyte *seen = RAW(kept);
    if (values > 0) memset(seen, 0, values);
    // Half the text's memory (its bytes, and an end and a cache slot per
    // value), less what a plain vector would take: a pointer per row, and
    // for each distinct string about 56 bytes and its text (R keeps one
    // "" for all). Values are looked at only until it is paid off.
    double owed = ((double) XLENGTH(BYTES(x)) + 16.0 * (double) values) / 2 - 8.0 * (double) n;
    for (R_xlen_t i = 0; i < n; i++) {
      R_xlen_t slot = slot_at(ints, reals, i, rows, from);
      codes[i] = slot < 0 ? NA_INTEGER : (int) slot;
      if (slot < 0) {
        flags[0] = 1;
      } else if (owed > 0 && !seen[slot]) {
        seen[slot] = 1;
        double length = ends[slot] - (slot == 0 ? 0 : ends[slot - 1]);
        if (length > 0) owed -= 56 + length;
      }
    }
    SEXP out = owed > 0 ? R_NilValue : R_new_altrep(packed_class, data, R_NilValue);
    UNPROTECT(2);
    if (out != R_NilValue) return out;
  }

  SEXP out = PROTECT(Rf_allocVector(STRSXP, n));
  SEXP cache = n > 0 ? cache_of(x) : R_NilValue;
  const SEXP *made = n > 0 ? STRING_PTR_RO(cache) : NULL;
  for (R_xlen_t i = 0; i < n; i++) {
    R_xlen_t slot = slot_at(ints, reals, i, rows, from);
    SEXP s = slot < 0 ? NA_STRING : made[slot];
    if (slot >= 0 && s == NA_STRING) s = packed_make(x, cache, slot);
    SET_STRING_ELT(out, i, s);
  }
  UNPROTECT(1);
  return out;
}

// A new packed column of n values and nbytes bytes of text, stored as
// element i of parent; *bytes and *ends receive its vectors to fill. With
// rows >= 0 the values are a dictionary and *codes receives an integer
// vector of rows codes to fill, NA_INTEGER for NA when has_na; with
// rows < 0, *codes is R_NilValue.
SEXP dtaparser_new_packed(SEXP parent, R_xlen_t i, R_xlen_t nbytes, R_xlen_t n, R_xlen_t rows, int has_na,
                         SEXP *bytes, SEXP *ends, SEXP *codes) {
  SEXP data = PROTECT(Rf_allocVector(VECSXP, 3));
  SEXP text = SET_VECTOR_ELT(data, 0, Rf_allocVector(VECSXP, 3));
  *bytes = SET_VECTOR_ELT(text, 0, Rf_allocVector(RAWSXP, nbytes));
  *ends = SET_VECTOR_ELT(text, 1, Rf_allocVector(REALSXP, n));
  *codes = rows < 0 ? R_NilValue : SET_VECTOR_ELT(data, 1, Rf_allocVector(INTSXP, rows));
  int *flags = LOGICAL(SET_VECTOR_ELT(data, 2, Rf_allocVector(LGLSXP, 2)));
  flags[0] = rows >= 0 && has_na;
  // Codes with an NA among them may not be a dictionary's (lib.rs, Strings).
  flags[1] = rows >= 0 && !has_na;
  SEXP x = SET_VECTOR_ELT(parent, i, R_new_altrep(packed_class, data, R_NilValue));
  UNPROTECT(1);
  return x;
}

// For a packed column with distinct values and no NA, list(values, codes):
// its distinct values as a character vector (for a subset, its source's,
// so some may be no row's) and each row's 0-based code (shared with the
// column, so not to be modified). NULL for anything else.
SEXP dtaparser_dictionary(SEXP x) {
  if (!ALTREP(x) || !R_altrep_inherits(x, packed_class) || !PACKED(x) || !DISTINCT(x) || HAS_NA(x))
    return R_NilValue;
  SEXP cache = cache_of(x);
  for (R_xlen_t i = 0; i < XLENGTH(cache); i++) packed_make(x, cache, i);
  SEXP out = PROTECT(Rf_allocVector(VECSXP, 2));
  SET_VECTOR_ELT(out, 0, Rf_duplicate(cache));
  SEXP codes = CODES(x);
  MARK_NOT_MUTABLE(codes);
  SET_VECTOR_ELT(out, 1, codes);
  UNPROTECT(1);
  return out;
}

// The parts of a column the writer can read without making R strings:
// 1 for a packed column, with *bytes, *ends and *codes as above (the
// codes R_NilValue when every row has its own value, NA_INTEGER for NA);
// 2 for a made one, with its ordinary character vector in *bytes; 0 for
// any other vector. Calls no R function that allocates or raises an
// error.
int dtaparser_packed_parts(SEXP x, SEXP *bytes, SEXP *ends, SEXP *codes) {
  if (!ALTREP(x) || !R_altrep_inherits(x, packed_class)) return 0;
  if (!PACKED(x)) {
    *bytes = R_altrep_data2(x);
    return 2;
  }
  *bytes = BYTES(x);
  *ends = ENDS(x);
  *codes = CODES(x);
  return 1;
}

// For the tests: c(state, dictionary). state is -2 for a vector that is
// not a packed column, -1 for a made one, and for a packed one the number
// of cache slots made so far, by it or a column sharing its text;
// dictionary is 1 for a packed column with a dictionary, else 0.
SEXP dtaparser_packed_state(SEXP x) {
  SEXP out = PROTECT(Rf_allocVector(REALSXP, 2));
  double *o = REAL(out);
  o[0] = -2;
  o[1] = 0;
  if (ALTREP(x) && R_altrep_inherits(x, packed_class)) {
    o[0] = -1;
    if (PACKED(x)) {
      SEXP cache = CACHE(x);
      o[0] = 0;
      if (cache != R_NilValue)
        for (R_xlen_t i = 0; i < XLENGTH(cache); i++) o[0] += STRING_ELT(cache, i) != NA_STRING;
      o[1] = DISTINCT(x) != 0;
    }
  }
  UNPROTECT(1);
  return out;
}

void dtaparser_init_packed(DllInfo *dll) {
  packed_class = R_make_altstring_class("packed_strings", "dtaparser", dll);
  R_set_altrep_Length_method(packed_class, packed_length);
  R_set_altrep_Duplicate_method(packed_class, packed_duplicate);
  R_set_altvec_Dataptr_method(packed_class, packed_dataptr);
  R_set_altvec_Dataptr_or_null_method(packed_class, packed_dataptr_or_null);
  R_set_altvec_Extract_subset_method(packed_class, packed_extract);
  R_set_altstring_Elt_method(packed_class, packed_elt);
  R_set_altstring_Set_elt_method(packed_class, packed_set_elt);
  R_set_altstring_No_NA_method(packed_class, packed_no_na);
}
