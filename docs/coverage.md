# Coverage

Coverage is a **ratchet**, owned by the org toolbelt rather than by this
repository. `.coverage-floor` is derived state, one floor per leg
(#2143): the release machinery re-derives each at every release as
`floor = min(90, measured - band)`, and no floor ever falls.

```bash
mise run coverage:check   # the gate: refuses a measurement below the floor
mise run coverage:adopt   # measures, and writes the floors that follow
```

Do not hand-edit `.coverage-floor`. `coverage:check` refuses a floor that
disagrees with the record inside the file, and reports it as drift rather
than repairing it. To adopt a new measurement deliberately, run
`mise run coverage:adopt`; to step a leg's floor DOWN, replace its
`<leg> measured` line with `<leg> reset: <reason>`, which a reviewer then
sees.

## What is measured, and what is not

`edtf-postgres` is not in the `rust` figure. The belt finds the workspace's
pgrx extensions from their manifests and leaves them out of that leg: an
extension's code runs inside the Postgres backend, so no other suite can
reach it, and its lines would read as uncovered.

That is not a hole in the evidence, it is a leg of its own. `test:pgrx`
runs the extension's suite in the gate at every declared Postgres major,
measures each run, and holds it to that major's floor, `pgrx-pg15` to
`pgrx-pg19`. The release builds and tests the extension again, each major
in its own container.

## The number

The `rust` floor is a line coverage percentage, measured with cargo-llvm-cov
in the one run `mise run test` makes of the suite — the stable toolchain, no
`--branch`. A previous incarnation of this repository asserted a stricter
invariant (zero uncovered lines and zero untaken branch sides, measured
under a pinned nightly). That measurement is not what gates now; if it is
wanted again it belongs in a repo task beside the belt's, not instead of it.
