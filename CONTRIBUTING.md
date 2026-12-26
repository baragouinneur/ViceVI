# Contributing to ViceVI

## Strict Clean-Room & Original-Fixture Policy

1. **No copyrighted material.** Never commit game executables, `.rpf` / `.ttpf` archives, extracted game assets, cipher tables (`tables.bin`), expanded key schedules (`keys.bin`), RSA private/public keys extracted from a game, or copyrighted wordlists.
2. **Original fixtures only.** All unit and integration tests must generate synthetic bytes in memory or in temporary directories via `vicevi-fixtures`.
3. **Verified specs only.** Do not guess undocumented binary fields. Unknown formats or sections must degrade gracefully to `SpecCoverage::UnverifiedRaw` and refuse unsafe structured writes.
4. **Update `docs/SPEC_COVERAGE.md`** whenever adding or upgrading a format parser or writer.
5. **Run verification before opening a PR:**
   - `cargo test --workspace`
   - `pnpm --dir apps/desktop/ui run build`
