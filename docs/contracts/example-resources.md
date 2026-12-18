# Example resource and workspace contract

Teaching images and attachments refer only to validated package keys under
assets/ or resources/. Images must be PNG, JPEG, BMP, GIF or WebP with matching
extension and recognized dimensions. The Core probes image headers (including
top-down/Core Header BMP and JPEG marker fill bytes), limits referenced image
files to 20 MiB and width × height to 16,000,000 pixels, and never decodes
pixels during CLI validation. Desktop editing additionally decodes referenced
images on open, import and apply. The decoder has a 128 MiB allocation budget
and limits animations to 512 frames and 128 MiB cumulative frame data.
Preview uses the first frame, reduced to at most 2048 pixels per side. The bytes of images,
attachments and execution resources remain unchanged. Unused files are retained
with warnings.

## Executable dependencies

Only Serial FG Send File arguments.path and BG Serial Send File
operation.arguments.path are input-file dependencies. Visit the recognized
FG/BG steps and both IF branches, FOR and WHILE recursively. Never scan
arbitrary strings, collect EXEs, or reinterpret output paths.
Inside the package these fields MUST name resources/... keys; the packaged
template.json is not a directly executable standalone Template. First validate
the original Template wire using existing Core. All dependency and identity
projections use the parsed Template's canonical serialized representation, not
a second interpretation of raw JSON. This includes permanent Template export.
Resolve only known fields to contained absolute local files, then validate the
resolved Template and call the existing Serial file preflight. Pack and Unpack
preserve the original package JSON bytes; importing a standalone Template
uses the existing Template serializer's canonical form. Missing, empty, unreadable or nonlocal resources
fail. General Template/Worker semantics and file-path Binding remain unchanged.

The standalone import API lists source paths before approval. The CLI requires
--import-resources when init --template has dependencies. Import copies to
new names under resources/, preserving byte content; identical source strings
may share one file, different sources with the same basename never overwrite.
Original files can be changed or deleted after import without changing the
snapshot. Before opening any dependency, import rejects Windows UNC paths
(including forward or mixed slashes) and device namespaces. Ordinary absolute
drive-qualified import sources may be on local or mapped drives; normal file
access and regular-file checks still apply. Only the copied local snapshot,
not the original source path, is used for Worker execution.
Source folder or archive inputs are copied into program-owned
temporary workspaces, not reopened during validation/execution.

## Path boundaries

Package keys follow the [package namespace](example-package.md). Every
reference must match the actual package entry name exactly, including the
case of each path segment, on every supported platform. A case-insensitive
filesystem must not silently resolve a misspelled key. Resolve inside the
controlled workspace, reject links/reparse points and check canonical
containment. On Windows internal canonical paths may use an
extended-length prefix. Produce an absolute drive-qualified Worker path,
check the candidate has no reparse components and canonicalizes back to the
same validated resource; reject UNC and nonlocal paths, including mapped
network drives. Check the drive type for the workspace and for the permanent
export destination when execution resources are present. Never change the
existing Serial contract by merely stripping a prefix. Unicode and spaces in
the native absolute path are distinct from ASCII package keys.

External source files are opened and checked as regular objects before copying;
a Linux FIFO/device is not opened for data access. Linux walks directories
using no-follow descriptors and uses procfs descriptor paths for anchored I/O.
Windows holds ancestor directory handles without delete sharing, rejects reparse
points and reads the checked file handle. Windows directory publication
renames the checked staging handle without releasing it or replacing an
existing destination. Permanent resource directory handles remain held through
the JSON commit. On Linux, name-based publication requires a normalized,
trusted output hierarchy: directories must be owned by the effective user or
root, writable shared ancestors must be sticky, and the destination parent
must not be group/other writable. Check before staging and before committing.
This allows ordinary private folders beneath /tmp but rejects shared writable
output parents. Read-only inputs do not have this ownership restriction.
Output staging and publication use the pinned destination parent; a
renamed/replaced parent is rejected rather than following its replacement.
Secure Example I/O requires Windows or Linux with /proc/self/fd available;
other platforms fail closed. Use a trusted destination whose staging contents
cannot be edited by untrusted processes (on Windows, appropriate folder ACLs).
This does not isolate processes with the same account or elevated privileges,
or guarantee permanent paths after a user moves or modifies exported files.

## Ownership and save

Each loaded snapshot has its own process-managed temporary workspace.
An Example owns a lease; a cloned Workspace lease keeps the entire snapshot
alive until the last holder releases it. Consumers must not mutate the
snapshot in place. Desktop current and editing assets use these leases.
Apply keeps stable file tokens and rebinds unchanged bytes to the newly
validated snapshot. History-only files retain their own immutable bytes,
without pinning an otherwise obsolete package. Clipboard and other actual
lease holders still keep their source alive until released. A main-window
Apply without an editor drops unneeded editing history. Desktop Run admission
checks the applied Example version and holds a cloned lease through terminal
execution and cleanup. Stop ACK alone does not release the lease. Existing
Worker cleanup contracts are unchanged.
On Linux the private workspace root is scoped to the effective UID within
the selected temporary directory, and must be owned by that UID with no group
or other permission bits. Before creation or cleanup, the selected temporary
directory hierarchy must be owned by the effective UID or root, with any shared
writable directories sticky; the workspace root itself remains private.
Trusted sticky /tmp and private temporary directories are supported.
Windows creates workspaces under the current user's
`%LOCALAPPDATA%/orchestrator-tool-example-workspaces` directory on a local
drive, using the profile's inherited Windows permissions. It checks and pins
non-reparse directories without inspecting account ACLs or modifying system
permissions. The old TEMP workspace root is not scanned or migrated.
Use the normal user profile directory, not an untrusted shared directory.
The root remains pinned while any workspace lease exists. Both platforms use
the workspace mechanism for archive scratch and Pack revalidation.
Abandoned workspace cleanup only considers recognized entries under
the current private root with a valid owner marker and an obtainable exclusive
process lock. Unknown or locked entries, other accounts' roots, and the legacy
unscoped Linux root are left alone. No user directory is scanned for cleanup.

Pack writes a same-filesystem temporary archive, syncs and fully validates the
staged bytes in a private workspace in the original validation mode before
publishing. Pack and Extract Template use the same checked file publication
boundary. Temporary directory and owner-marker cleanup guards are retained
through construction; ordinary failures reclaim the owned artifacts when safe.
The default forbids overwrite; explicit --overwrite allows replacement of a
regular target. An unsuccessful save must not replace an existing valid
package. Unpack and init copy into a private same-parent staging directory and
publish it without replacing an existing destination. Recursive cleanup is confined
to the held staging directory, not the user destination. An interrupted
process or a failure where the staging name cannot safely be verified may
leave a staging directory, not a partially published package.

Extract Template allocates a unique resource folder alongside a new standalone
JSON, copies only used execution dependencies, validates the permanent absolute
paths, then publishes the synchronized JSON without overwrite as the commit
point. Failed staging removes the new resource folder; existing JSON and
resources are not replaced. The successful JSON does not depend on a temporary
workspace. Standalone JSON is local to the destination computer; only the
Example package is portable.

## Standalone load and reading export

**Load as Template** validates the package and installs the Workflow without
its teaching document. When the Workflow uses packaged execution resources,
the user chooses a new Template path and Core publishes permanent resources
beside it through the same extraction mechanism used by the CLI.

HTML export uses the existing limited image decoder and PNG preview path.
It does not modify source resources. File attachments and Send File resources
are not embedded as downloadable content. Send File Reference settings
use portable package keys in place of resolved workspace paths.
