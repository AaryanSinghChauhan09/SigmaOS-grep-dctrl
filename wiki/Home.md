# SigmaOS-grep-dctrl

grep-dctrl(1)-compatible Debian control-file search

**Status:** Implemented · stability `stable` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `grep-dctrl`, `sigmaos-grep-dctrl`
- **Depends on:** none declared
- **Test evidence:** `21 tests; 0 diffs vs grep-dctrl across 170+ differential cases`
- **Next milestone:** Hardware and runtime integration

## Modules

- `dctrl`

## Overview

grep-dctrl(1)-compatible Debian control-file search

- **Category:** System Utilities
- **Engine:** grep-dctrl
- **Tier:** 2
- **Language:** Rust
- **Provides:** `grep-dctrl`, `sigmaos-grep-dctrl`

Part of the [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS)
multi-repository component ecosystem.

## Build & Test

```sh
cargo build
cargo test
```

## Contract

This component declares its interface in `COMPONENT.toml`:

- `provides` — capabilities other components may depend on
- `depends_on` — component names this component requires

## License

GPL-3.0-or-later — see [LICENSE](../LICENSE).

## What's next

- Declared next milestone: Hardware and runtime integration
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-grep-dctrl)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
