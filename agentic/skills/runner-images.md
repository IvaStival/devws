+++
description = "Build a lane image that has every tool its checks call, and prove it before handing it over"
roles = ["infra"]
+++
# Runner images

A lane image runs every check of its lane with no network. A tool missing
from it fails work that was right: once, a missing `shellcheck` blocked a
whole step after it was done.

## Before you build

- List every command the lane's checks run, and every tool those commands
  call: linters (`shellcheck`, `clippy`, `eslint`), test runners, compilers,
  code generators.
- Find the versions the project pins: lock files, `rust-toolchain`,
  `.nvmrc`, `.tool-versions`.

## Build

- Install the tools and bake dependencies into folders outside the
  workspace (`/vendor`, `/node_modules`, a cargo home). Copy only the
  manifests in, never the source.
- End the Dockerfile clean: no `/root/.ssh`, no credentials, no build
  secrets left in a layer.

## Prove it

1. `image_try` every check command, with the lane's `image_mounts`, as the
   runner will run it: no network, a read-only snapshot, caches in `/tmp`.
1. `image_check`: the isolation preflight. Fix every rule it names and
   rebuild.
1. Report the image ID, its `image_mounts`, and each check command by
   profile name with its timeout. Say which commands you tried and that
   they passed.
