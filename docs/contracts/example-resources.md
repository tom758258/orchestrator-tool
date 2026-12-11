# Example resource and workspace contract

Teaching images and attachments refer only to validated package keys under
assets/ or resources/. Images must be PNG, JPEG, BMP, GIF or WebP with matching
extension and recognized dimensions. The Core probes image headers with
imagesize, limits referenced image files to 20 MiB and width × height to
16,000,000 pixels, and never decodes pixels or starts a renderer. Actual bounded
decode/animation memory validation is required when image rendering/import
is integrated. The bytes of images, attachments and execution resources remain
unchanged. Unused files are retained with warnings.

## Executable dependencies

Only Serial FG Send File arguments.path and BG Serial Send File
operation.arguments.path are input-file dependencies. Visit the recognized
FG/BG steps and both IF branches, FOR and WHILE recursively. Never scan
arbitrary strings, collect EXEs, or reinterpret output paths.
Inside the package these fields MUST name resources/... keys; the packaged
template.json is not a directly executable standalone Template. First validate
the original Template wire using existing Core, resolve only known fields to
contained absolute local files, then validate the resolved Template and call the
existing Serial file preflight. Missing, empty, unreadable or nonlocal resources
fail. General Template/Worker semantics and file-path Binding remain unchanged.

The standalone import API lists source paths before approval. The CLI requires
--import-resources when init --template has dependencies. Import copies to
new names under resources/, preserving byte content; identical source strings
may share one file, different sources with the same basename never overwrite.
Original files can be changed or deleted after import without changing the
snapshot. Source folder or archive inputs are copied into program-owned
temporary workspaces, not reopened during validation/execution.

## Path boundaries

Package keys follow the [package namespace](example-package.md). Resolve
inside the controlled workspace, reject links/reparse points and check
canonical containment. On Windows internal canonical paths may use an
extended-length prefix. Produce an absolute drive-qualified Worker path,
check the candidate has no reparse components and canonicalizes back to the
same validated resource; reject UNC and nonlocal paths. Never change the
existing Serial contract by merely stripping a prefix. Unicode and spaces in
the native absolute path are distinct from ASCII package keys.

## Ownership and save

Each loaded snapshot has its own process-managed temporary workspace.
An Example owns a lease; a cloned Workspace lease keeps the entire snapshot
alive until the last holder releases it. Consumers must not mutate the
snapshot in place. Future current/draft/history/export/run ownership will use
the same lease; Stop ACK is not terminal Worker completion. The implementation
does not connect Run/Stop to this lease or change any Worker cleanup contract.
Abandoned workspace cleanup only considers recognized entries under the
program's private workspace root with a valid owner marker and an obtainable
exclusive process lock. Unknown or locked entries are left alone. No user
directory is scanned for cleanup.

Pack writes a same-directory temporary archive, syncs and fully validates the
staged bytes before publishing. The default forbids overwrite; explicit
--overwrite allows replacement of a regular target. An unsuccessful save must
not replace an existing valid package. Unpack claims a new destination and
publishes the required manifest last; failed copying removes only the new
destination. The directory operation is not a general atomic multi-file
transaction; an interrupted process may leave an invalid partial directory.

Extract Template allocates a unique resource folder alongside a new standalone
JSON, copies only used execution dependencies, validates the permanent absolute
paths, then publishes the synchronized JSON without overwrite as the commit
point. Failed staging removes the new resource folder; existing JSON and
resources are not replaced. The successful JSON does not depend on a temporary
workspace. Standalone JSON is local to the destination computer; only the
Example package is portable.
