# Atomic snapshot

Salient builds against the Atomic engine sources in this directory, including
the Atomos library it vendors at `vendor/atomos`. The base revision is
`81bdf6eac0387dc63464511d4e50136dd6c627b3` of the local Atomic repository.

The snapshot was taken on 2026-12-22 from the **working tree**, not the commit:
it includes Atomic's uncommitted changes and untracked files at that time, which
are needed to compile. It holds every file listed by
`git ls-files -co --exclude-standard` (117 files), copied byte for byte and
verified by SHA-256. The root `Cargo.lock` was seeded from Atomic's.

## Local edits

None. This file is the only addition.

## Refreshing

From the Salient root, in Git Bash, with `SRC` set to the Atomic checkout:

```sh
git --no-optional-locks -C "$SRC" ls-files -co --exclude-standard > /tmp/atomic-files
rm -rf vendor/atomic
while IFS= read -r f; do
  mkdir -p "vendor/atomic/$(dirname "$f")"
  cp "$SRC/$f" "vendor/atomic/$f"
done < /tmp/atomic-files
```

Then restore this file, update the revision, date and file count, re-apply any
local edits listed above, and run `cargo test --workspace`. Compare
`Cargo.lock` with Atomic's if dependency versions changed.
