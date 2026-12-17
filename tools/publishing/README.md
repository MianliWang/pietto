# Rehearse a signed release handoff

The [workflow example](publish-pypi.yml.example) is inactive. The
[current release process](../../docs/development.md#lean-gate-v3) remains
the only publication path. Never combine this candidate with an executed
release script. That script already creates its own annotated tag and
uploads to PyPI. No existing tag needs changing.

## What the verifier checks

Use an independently trusted checkout and a reviewed OpenSSH
[allowed signers file](https://man.openbsd.org/ssh-keygen#ALLOWED_SIGNERS)
kept outside both checkout and artifact. Restrict the public key to the
principal `pietto-release` and namespace `git`. Check the key fingerprint
out of band and remove revoked keys before use. No private key is needed.

A proposed SSH-signed annotated tag `v0.2.N` must directly name the approved
commit. Its message must be exactly the following, with substitutions,
lowercase hex digests and a final newline.

```text
pietto 0.2.N

SHA256SUMS-SHA256: <sha256 of the approved SHA256SUMS bytes>
Gate2-SHA256: <sha256 of the approved gate2.json bytes>
```

From the repository root, supply the SHA-256 of the **independently reviewed**
[Gate 2 summary](../../docs/development.md#lean-gate-v3). Obtain it from
the release preflight before tagging. The verifier compares its digest to
the signed text. It cannot establish the truth of test results by hashing
a record. Keep the original logs for rechecking.

```bash
python3 -B -m scripts.verify_candidate --commit "$COMMIT" \
  --gate2-sha256 "$GATE2_DIGEST" --allowed-signers "$SIGNERS" --dist-dir "$DIST"
```

The command verifies the SSH signature over the raw Git tag, the selected
commit, version, exact four-wheel set and checksums, and packaged metadata
and files against Git blobs. Add `--stage NEW_DIR` to write only the checked
wheel bytes. A failed check creates no staging directory. Discard a partial
directory if the subsequent write fails. The verifier never signs, fetches
or uploads. See the [inventory limits](../../docs/supply-chain.md#limits-of-the-evidence)
for the difference between packaged files and native code.

## Rehearse without credentials

Run `make precommit`. The release tests inspect the full message and
OpenSSH arguments using a test double. They exercise changed digests, wrong
commits, nested tags, signature failure, changed bytes and staging into an
existing directory. No test signs anything. For an existing unsigned tag
the verifier should refuse it. Never create a replacement to make this
exercise pass.

## Conditions for a future switch

1. Obtain separate owner approval for the identity, scope, bytes and channel.
   Establish protected main and tag rules, designated signers and revocation
   procedures. Recheck all action pins and the build workflow with the owner.
   Split the current release automation first so a GitHub release can use
   the reviewed signed tag without publishing to PyPI a second time.
2. Require clean Gate 2 evidence for the release tree, full successful
   `ci.yml`, `windows.yml` and `rust-release.yml` on that exact commit,
   the artifact comparison, the Linux wheel content comparison and both
   byte-identical independent rebuilds **before** authorizing the tag.
   Keep the release preflight and explicit approval of the four wheels.
   The example checks the release run. It relies on this earlier review for
   the other workflows and rebuilds.
3. Protect a `pypi` environment with required independent reviewers,
   no self-approval and only protected main. Configure
   `PIETTO_RELEASE_ALLOWED_SIGNERS` as a protected repository variable
   containing only the reviewed public signers. The read-only job must be
   able to see it. Register the exact repository, intended workflow filename
   and environment with [PyPI](https://docs.pypi.org/trusted-publishers/using-a-publisher/).
   Rehearse separately with a test identity before any production switch.
4. The read-only job checks the build identity and tag and transfers the
   verified wheels by artifact ID. Reviewers must compare the commit, run,
   signers and both digests to independent evidence before unlocking the
   publishing job. Only that job has `id-token: write`. It checks out no
   source and runs no build. Restrict access to change the workflow and
   signer variable as carefully as publishing access. Read the
   [PyPI security model](https://docs.pypi.org/trusted-publishers/security-model/).
5. After any authorized switch, compare all published hashes and verify
   the [PyPI attestations](https://docs.pypi.org/attestations/producing-attestations/)
   against the intended repository, workflow and commit. Stop on any partial
   upload or mismatch. Do not skip existing distributions or retry a failed
   publication automatically.
