// The active bindings that column_env() (R/assign.R) evaluates among.

#include <R.h>
#include <Rinternals.h>
#include <Rversion.h>

// R 4.5 replaced the closure accessors with these.
#if R_VERSION < R_Version(4, 5, 0)
#define R_ClosureFormals(f) FORMALS(f)
#define R_ClosureBody(f) BODY(f)
#define R_ClosureEnv(f) CLOENV(f)
static SEXP R_mkClosure(SEXP formals, SEXP body, SEXP env) {
  SEXP f = PROTECT(Rf_allocSExp(CLOSXP));
  SET_FORMALS(f, formals);
  SET_BODY(f, body);
  SET_CLOENV(f, env);
  UNPROTECT(1);
  return f;
}
#endif

// Binds each of the list `columns` in `env`, by name, to a copy of the
// function `binding` that finds its own `name` and `col` before
// `binding`'s variables. The body is shared, so it stays compiled.
// From the last to the first, so of two columns of one name the first
// is found, as `x[[name]]` finds it.
SEXP dtatools_bind_columns(SEXP env, SEXP columns, SEXP binding) {
  if (TYPEOF(env) != ENVSXP || TYPEOF(columns) != VECSXP || TYPEOF(binding) != CLOSXP)
    Rf_error("dtatools: expected an environment, a list and a function");
  R_xlen_t n = XLENGTH(columns);
  SEXP names = PROTECT(Rf_getAttrib(columns, R_NamesSymbol));
  if (n && (TYPEOF(names) != STRSXP || XLENGTH(names) != n)) Rf_error("dibble: the columns have no names");
  SEXP formals = PROTECT(R_ClosureFormals(binding));
  SEXP body = PROTECT(R_ClosureBody(binding));
  SEXP parent = PROTECT(R_ClosureEnv(binding));
  SEXP name_symbol = Rf_install("name");
  SEXP col_symbol = Rf_install("col");
  for (R_xlen_t i = n; i-- > 0;) {
    SEXP name = STRING_ELT(names, i);
    if (name == NA_STRING) Rf_error("dibble: column %d has no name (NA)", (int) (i + 1));
    SEXP own = PROTECT(R_NewEnv(parent, FALSE, 0));
    Rf_defineVar(name_symbol, PROTECT(Rf_ScalarString(name)), own);
    Rf_defineVar(col_symbol, VECTOR_ELT(columns, i), own);
    SEXP f = PROTECT(R_mkClosure(formals, body, own));
    R_MakeActiveBinding(Rf_installTrChar(name), f, env);
    UNPROTECT(3);
  }
  UNPROTECT(4);
  return R_NilValue;
}
