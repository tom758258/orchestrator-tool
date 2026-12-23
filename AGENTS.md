# Agent Instructions

These instructions define long-term, repository-specific boundaries for agents working on orchestrator-tool. Keep changes small and avoid building future layers before a concrete requirement exists.

## 1. Project Context

- Read the affected code and relevant documentation before changing behavior.
- Keep the product structure as Core / CLI / Desktop unless the user explicitly approves an architecture change.
- The Desktop application uses Tauri 2, but Tauri is a presentation/application layer rather than the orchestration core.
- The CLI is an engineering and diagnostic interface. It is not required to mirror advanced Desktop workflow-building features.

## 2. Architecture Boundaries

- The root virtual Cargo workspace contains only `crates/orchestrator-tool-core` (library `orchestrator_tool`) and `crates/orchestrator-tool-cli` (binary `orchestrator-tool`).
- CLI depends on Core. Keep CLI behavior and clap out of Core. CLI must remain independent of Desktop and Tauri.
- Desktop at `apps/desktop/src-tauri` depends directly on Core at build time and runtime. Keep CLI out of Desktop and keep Tauri, frontend frameworks, TypeScript, and WebView APIs out of Core.
- Keep Tauri commands thin. Tool discovery, process management, workflow validation, scheduling, template semantics, and tool adapters belong in Core.
- Do not introduce WebUI, an HTTP server, VISA/SCPI control, embedded Python, tool contracts, IPC schemas, workflow schemas, or plugin systems without a concrete requirement.

## 3. External Tool Boundary

- External programs such as meters-tool, powers-tool, scopes-tool, and wavegen-tool remain external tools. The orchestrator must not duplicate their instrument-specific VISA, SCPI, model, or safety logic.
- Keep tool identity separate from tool-specific adapters and contracts so additional external tools can be added later without redesigning shared process and registry infrastructure.
- Do not guess or prematurely define external tool contracts while those contracts are still evolving.

## 4. Platform And Packaging

- Development and deployment are Windows-first, but use Rust path and process abstractions that do not unnecessarily hard-code Windows behavior in Core.
- Do not add a pinned Rust toolchain, minimum Rust version, Tauri dependencies, async runtime, serialization framework, or other dependency until the implementation needs it.
- Core and CLI share the workspace version, root Cargo.lock and target directory. Desktop stays outside the workspace with its own Cargo.lock and target directory.

## Desktop Tool Integration Consistency

- Follow existing Desktop conventions for equivalent Tool operations: controls, labels, layout, default expansion, interaction flows, and feedback.
- Reuse existing shared components and localization keys when their semantics match. Tool-specific CLI commands and checks alone do not justify different user-facing controls.
- Keep justified functional, contractual, and safety differences. Compare the affected UI and Help with existing Tools before review; verify shared behavior and default states with proportional focused checks, not an exhaustive matrix.

## 5. Testing And Validation

- Follow [Testing Guidelines](docs/testing-guidelines.md) for test selection,
  evidence boundaries and reporting; this section remains authoritative for
  baseline commands and testing constraints.
- Default tests and validation must not require real instruments.
- Prioritize tests that protect important system behavior, public contracts,
  cross-component integration, and safety boundaries. Test each contract
  primarily at its owning layer; avoid redundant cross-layer coverage unless
  needed to verify actual integration behavior.
- Do not automatically add permanent regression tests for every minor bug fix.
  Prefer improving or consolidating existing coverage. Avoid tests coupled to
  private implementation details, source text, incidental execution order, or
  non-contractual wording unless they protect an explicit contract or safety
  requirement. Keep test complexity and maintenance cost proportional to risk.
- Run the narrowest relevant checks first, then the package checks when practical.
- Keep integration tests under the owning package's `tests/`. Tests requiring the CLI binary (including the custom Worker harness and its support modules) belong to CLI. Shared fixtures stay in `tests/fixtures/` at the repository root.
- Root workspace baseline checks cover Core and CLI:
  - `cargo fmt --all --check`
  - `cargo clippy --locked --all-targets --all-features -- -D warnings`
  - `cargo test --locked`
  - `cargo build --locked`
- Desktop frontend baseline checks (from `apps/desktop`):
  - `npm ci`
  - `npm test`
  - `npm run typecheck`
  - `npm run build`
- Desktop Tauri baseline checks (from the repository root):
  - `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check`
  - `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings`
  - `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml`
- Report failed, skipped, blocked, or unexecuted verification steps rather than implying they passed.
- Reserve `scripts/release-acceptance.ps1` for Windows release candidates and packaging/distribution validation, not routine documentation or code changes. It must be hardware-free and separate from live external Tool verification. Do not publish a release because ordinary CI or build smoke passed.

## 6. Scope Control

- Prefer the smallest implementation that establishes the current requirement.
- Keep security and implementation complexity proportional to approved requirements, real usage and concrete risks. Prefer existing OS and standard library mechanisms.
- Do not silently expand the threat model, impose new account or environment policies, or turn unapproved restrictions into contracts.
- Review necessity, requirement alignment and normal-environment compatibility as well as correctness; avoid disproportionate dependencies, maintenance and tests.
- Do not implement future phases opportunistically.
- Ask for user confirmation before changing durable component ownership, contract boundaries, workflow/template semantics, external process lifecycle semantics, or distribution strategy.

## 7. Documentation Boundary

- Keep the root README as the project overview and entry point, not a complete specification dump.
- Keep USER_GUIDE content operator-facing. Put build, validation, maintainer, architecture, and contract details in the README or focused documentation.
- Maintain the Desktop User Guide in both English and Traditional Chinese. When operator-facing behavior documented in either guide changes, update `docs/desktop/USER_GUIDE.md` and `docs/desktop/USER_GUIDE.zh-TW.md` in the same change and keep their user-facing semantics aligned.
- Keep tracked documentation durable; do not add transient review notes, temporary validation results, or run-specific evidence.
- Generated Help runtime files must not be edited by hand. Canonical Help content and presentation sources live under `docs/`; use `scripts/generate_help.py --write` after changing either User Guide or another Help source (without `--write` it only generates a preview under `.tmp_tests/generated_help/`) and keep the tracked generated bundle synchronized. Do not expand the Help architecture or scope without a concrete requirement.
- Maintain the official Examples under `examples/`. Keep each localized manifest and document aligned with the shared Template and execution resources. Verify both editions through the Desktop build, which packages only Strict-validated inputs. Follow the [Example Teaching Authoring Guidelines](docs/example-authoring-guidelines.md) when writing or rewriting Example teaching documents.
