# On Windows, dtaparser links with Rust's LLD

From 25 December 2026, every Windows job of `r-packages` crashed at the
first dtaparser test, on an unchanged main. The runners had moved from
Rust 1.100.1 to 1.101.0, and from haven 2.6.0 to 2.6.1. Tested apart on
`windows-latest`, haven made no difference and Rust did.

Rust 1.101 keeps thread-local variables in Windows' own thread-local
storage on the GNU targets
([rust#159021](https://github.com/rust-lang/rust/pull/159021)), and so
needs GNU ld 2.44 or later
([compiler-team#993](https://github.com/rust-lang/compiler-team/issues/993)).
R links a package with Rtools' gcc, and Rtools45 has ld 2.43.1. That
one adds a base relocation to each thread-local offset, so when Windows
loads the DLL anywhere but at its preferred address, the offsets are
wrong and the first use of one crashes R.

dtaparser's DLL, linked each way, on R 4.6 and R 4.5 alike:

| Rust | linker | 32-bit relocations | dtaparser's tests |
|---|---|---|---|
| 1.100.1 | Rtools' ld 2.43.1 | 0 | pass |
| 1.100.1 | Rust's LLD | 0 | pass |
| 1.101.0 | Rtools' ld 2.43.1 | 64 | crash |
| 1.101.0 | Rust's LLD | 0 | pass |

## Decision

`Makevars.win` has gcc link with the LLD in rustc's own directory
(`-fuse-ld=lld -B...`), for every Rust version. rustup installs it with
rustc, so there is nothing more to install, and the linker is always
one that Rust version supports. If it is missing, gcc uses another LLD
if there is one on the path, which is as good, or stops with "cannot
find 'ld'"; it never uses Rtools' ld.

## Not done

- **Pin Rust 1.100 in CI.** The published binaries would work, but a
  package built from source with a current Rust would still crash, and
  the pin would age.
- **Use LLD only for Rust 1.101 and an old ld.** Two ways to link, of
  which CI would test one.
- **Wait for an Rtools with ld 2.44.** R 4.5 and 4.6 both use Rtools45.
  Once it has 2.44, this can go.
