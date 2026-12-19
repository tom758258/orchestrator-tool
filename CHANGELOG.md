# Changelog

## [Unreleased]

### Changed
- Update Tauri dependencies (tauri 2.13.1, @tauri-apps/api 2.13.0) to adopt the upstream Windows multi-resolution ICO icon fixes.

## [0.2.0] - Unreleased

### Changed
- Execute and validate Stateful Powers SIM writes and Safe-Off; reread manual protection status after simulated Clear Protection.
- Migrate external Worker integration to Common Worker v3.
- Update orchestration integration for the new Common contracts.

### Breaking Changes
- Version 0.2.0 is not backward compatible with 0.1.0.
- External Workers must satisfy the supported Common Worker v3 compatibility requirements.
