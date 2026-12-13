# Status

Current lifecycle authority is live `main` plus its natural exact-head CI;
documentation does not supersede that evidence.

| Item | State |
| --- | --- |
| Repository package and CLI | `0.2.6` public alpha, the release of the repairs that the external review of `0.2.5` asked for, published from its release commit `7e58863beec4d796c0b08e04fe4afe508ef6dee0` (tag `v0.2.6`, tag object `3b5806c1eae0fd18573f68283907b68f50f117f3`), which changes only version owners and documentation and follows the record of the owner's answers of 2026-12-12 (PL.161), the other commit of its release batch, on `088dc1f1c`, the head of the batch B6, whose [natural exact-head CI `48997922199`](https://github.com/MianliWang/pietto/actions/runs/48997922199), push/main attempt 1, passed all 43 jobs. The two were fast-forward pushed on `088dc1f1c` on 2026-12-13 at 00:53:07Z after the release commit's Python 3.13 Gate 2 on tree `2c890c4236b406f47fadaf908d6d6ec461f14574` had passed 12,964 tests with 204 skips (20 workers; pytest 130.30 s, 153.2 s in all), with the native checks, the package smoke, the corpus against `0.2.3`'s outcomes, the execution and qualified cells and the 14 server sets; an earlier Gate 2 on a tree before the repairs of the batch audit's rounds 2 to 4 passed and is kept (PL.162). Its [natural exact-head CI `49048072963`](https://github.com/MianliWang/pietto/actions/runs/49048072963), push/main attempt 1, passed all 43 jobs in about 10.53 minutes, and the dispatched Windows run `49049143975` passed its 15 jobs and the dispatched release-wheel run `49049146312` its 13, whose two builds of each wheel were byte-equal; before the publication the lead's two local rebuilds of the Linux x86-64 wheel were byte-equal to CI's (PL.153 (3), PL.162). From 02:43:15Z to 02:45:33Z on 2026-12-13 the lead's release script (PL.162) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.6) with the four wheels and `SHA256SUMS`, and uploaded the four wheels to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded, and the Linux x86-64 wheel is byte-identical to the wheel that the Gate 2 built. `SHA256SUMS` lists `ffb7ca0e5e8a710b952443c7ab5eb229f8058693429aead37caa333690fa5bbb` for `pietto-0.2.6-cp313-abi3-macosx_11_0_arm64.whl`, `68cf7390e2e6d2d66fe2529438b9a0466ebdf99910bea24395ac977f550bac2f` for `pietto-0.2.6-cp313-abi3-manylinux_2_28_aarch64.whl`, `123aeba1f418c28578dc4df8291608aabaf0237567285d8da58f361ad3e96626` for `pietto-0.2.6-cp313-abi3-manylinux_2_28_x86_64.whl` and `5f40ffcad49d21397d890d2bd75582dece2ce12737623402d6258b121c169db0` for `pietto-0.2.6-cp313-abi3-win_amd64.whl`. The lead's read-back from PyPI then passed (PL.162). `0.2.6` carries all the work published on `main` after `0.2.5`: B6's external-review lanes (the platform and contract pages, the upgrading page and guides, the import hints of PL.159, the `--all` selector error, linear parse recovery on two more error shapes and faster project preparation and batch emission), project mode's refusal of window count literals beyond signed 64 bits (PL.158 (2)) and CI topology 8 (PL.160); the owner's answer of 2026-12-12 (PL.161 (8), P87-4; see the [decision record](decisions.md)) covers its release steps. The [release notes](release-notes.md) list its breaking changes and repairs against `0.2.5` and its known limitations; the conformance register's row RG-0002 masks the printed version, `0.2.6` where the stored outcomes print `0.2.3`. The published `0.2.5` public alpha, the release of package compilation (PL.156 (2)), comes from `b16e2234c0e843af710ae3fc54f8c609dc0f32ce` (tag `v0.2.5`, tag object `54569e411d49e0f1a808e91c7078af78cf091375`), the repair child of its release commit `4e7828fd4`. The release commit changes only version owners and documentation and follows `83b3ee07a`, the repair of one test that PC2's head `26b04e0c9` opened a job workspace in on any storage (that head's natural CI `48711546142` failed it in both runtime partitions on hosted storage, and the head is kept); the two were fast-forward pushed on `26b04e0c9` on 2026-12-11 at 06:10:39Z after the release commit's Python 3.13 Gate 2 on tree `c7b08e0663ed87bd8ec7e1c6e1c40ff4b273ddf9` had passed 12,944 tests with 205 skips, with the native checks, the package smoke, the corpus against `0.2.3`'s outcomes, the execution and qualified cells and the 14 server sets. Its natural exact-head CI `48726256103` passed all 45 jobs and the dispatched release-wheel run `48728401527` its 13, but the dispatched Windows run `48728398454` failed 2 of its 7 jobs in one test that PC added, which wrote its sources with Windows line endings, a failure read under PL.135 (3), and the release commit is kept. Its child `b16e2234c`, which writes those sources as bytes, was fast-forward pushed at 07:36:11Z after its Gate 2 on tree `0d87117861e95dfc0385445ad8edc62371dadead` had passed 12,944 tests with 205 skips (20 workers; pytest 79.70 s, 91.1 s in all) and built the wheel and ran its package smoke, with the native closure unchanged and so no native checks, corpus, execution, qualified, probes or server cells run again; [natural exact-head CI `48737690324`](https://github.com/MianliWang/pietto/actions/runs/48737690324), push/main attempt 1, passed all 45 jobs in about 30.8 minutes, and the dispatched Windows run `48737707849` passed its 7 jobs and the dispatched release-wheel run `48737711127` its 13, whose two builds of each wheel were byte-equal. Two earlier Gate 2 runs on the release path, each on a tree before one of the batch audit's repairs, were stopped by the lead before their verdicts and are kept (PL.157). From 23:24:40Z to 23:27:00Z on 2026-12-11 the lead's release script (PL.157) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.5) with the four wheels and `SHA256SUMS`, and uploaded the four wheels to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded, and the Linux x86-64 wheel is byte-identical to the wheel that the child's Gate 2 built, but the lead ran the two local rebuilds of that wheel that PL.153 (3) requires only after the publication, on 2026-12-12, both byte-equal to the released wheel, which the owner accepted as the correction (PL.157). `SHA256SUMS` lists `1b94ef6e31a80ffe64b4aa442a11ae9077f15e6c0ff5084e52708b32dd614acf` for `pietto-0.2.5-cp313-abi3-macosx_11_0_arm64.whl`, `46c9bc9a8c0382ddbb41a3ebda737eef09810c69c43d24c1b9440d9a02ea480e` for `pietto-0.2.5-cp313-abi3-manylinux_2_28_aarch64.whl`, `afc59662ff1db6ebf8d6d4e8a15b6732a605dc09c7319739674cca6580a78949` for `pietto-0.2.5-cp313-abi3-manylinux_2_28_x86_64.whl` and `8caf3c8085ae9ee13023993ab212918c16469337d464b080cc933948d1f1f68b` for `pietto-0.2.5-cp313-abi3-win_amd64.whl`. The lead's read-back from PyPI then passed (PL.157). `0.2.5` carries all the work published on `main` after `0.2.4`: the package-compilation work package PC, its package-root completion PC2 and the fixes batch, with the Windows wheel's deterministic C++ names (PL.156 (3)); the owner's answer of 2026-12-10 (PL.156 (2), as the lead reads it; see the [decision record](decisions.md)) covers its release steps. The [release notes](release-notes.md) list its breaking changes and repairs against `0.2.4` and its known limitations; the conformance register's row RG-0002 masks the printed version, `0.2.5` where the stored outcomes print `0.2.3`. The published `0.2.4` public alpha, the switch to the native build (PL.152 (1)), comes from the release commit `6252e0485b9576f2a6dc129c87f6ea03a5a036e5` (tag `v0.2.4`, tag object `0b7d2600783c17b2941b5322601884b5c4163fcd`), which follows `90-PG`, the head `f45007a9` of the switch batch L5, whose natural CI `48459443997` passed all 45 jobs, and changes only version owners, documentation and the conformance register's row that masks the printed version (RG-0002). The release commit was fast-forward pushed on `f45007a9` on 2026-12-10 at 11:56:35Z. Its Python 3.13 Gate 2 on tree `c329de2241544c3a5d70fcaf191c89a3812ee971` passed 12,707 tests with 203 skips (20 workers; pytest 352.27 s, 373.2 s in all), with the native checks, the package smoke, the corpus against `0.2.3`'s outcomes, the execution and qualified cells and the 14 server sets, and [natural exact-head CI `48540473123`](https://github.com/MianliWang/pietto/actions/runs/48540473123), push/main attempt 1, passed all 45 jobs in about 16.0 minutes; the dispatched Windows run `48543307165` passed its 7 jobs and the dispatched release-wheel run `48543312528` its 13, whose two builds of each wheel were byte-equal. Three earlier Gate 2 runs on the release path failed and are kept, each with a known cause and a repair that left the wheel's members and file contents unchanged (PL.135 (3)): one on an earlier tree, whose cells that print the version needed RG-0002, and two on the final tree in the sandbox's server cells, repaired outside the repository (PL.155). From 13:40:19Z to 13:42:46Z on 2026-12-10 the lead's release script (PL.155) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.4) with the four wheels and `SHA256SUMS`, and uploaded the four wheels to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded, and the Linux x86-64 wheel holds the members and file contents of the wheel that the Gate 2 built, but the lead ran the two local rebuilds of that wheel that PL.153 (3) requires only on 2026-12-12, both byte-equal to the released wheel, which the owner accepted as the correction (PL.157). `SHA256SUMS` lists `9c22eb40ccac1f4eaa229cf9af9c85ba48c3b5c3a73c6a77c8e71e7498dc6822` for `pietto-0.2.4-cp313-abi3-macosx_11_0_arm64.whl`, `6ee81f2c9551a7f014936b461e37d15dfe537958570111abeafa7d511bae8af3` for `pietto-0.2.4-cp313-abi3-manylinux_2_28_aarch64.whl`, `b68790a19a39763b1dee1dfc68ae6b95453a0985e2178787756b16e35c224c83` for `pietto-0.2.4-cp313-abi3-manylinux_2_28_x86_64.whl` and `76102cbc3772f1a83e917ef03e115b36cfe61b24bbc5e4f7e15558925015b935` for `pietto-0.2.4-cp313-abi3-win_amd64.whl`. The lead's read-back from PyPI then passed (PL.155). `0.2.4` carries all the work published on `main` after `0.2.3`, Phase90's landings L1 to L5 among it: it installs only the native build, from four `cp313-abi3` wheels and no sdist, on CPython 3.13 or later; the owner's conditional pre-authorization of 2026-12-08 (PL.153 (1); see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its breaking changes and repairs against `0.2.3`, its known differences from it and its known limitations. The published `0.2.3` public alpha, the freeze release (PL.127), comes from the release commit `6e2883f3a7bde65d786d53a2f2f2d2f3a405c8d0` (tag `v0.2.3`, tag object `c4602b3c404a82c8d0c26a0b5b5ab99a1d51a4fe`), which follows Phase83's record commit `28f49325`, the other commit of its release batch, on the freeze batch γ's head `91e531ed` (PL.135) and changes only version owners and documentation. The two commits of that batch were fast-forward pushed as one batch on `91e531ed` on 2026-12-04 at 19:08:00Z. Their Python 3.13 Gate 2 on tree `fa4d18829006cbd2c1d7a4fb45ca19b6a14e61cf` passed 37,826 tests with 328 skips (20 workers; pytest 717.50 s, 766.3 s in all), its package smoke with the consumer sample in every cell and the six interop consumers passed, the `sqlite_file` route's tests run with the `arrow` extra passed 107 with none skipped and the DuckDB extra start passed 321 tests, and [natural exact-head CI `47405077146`](https://github.com/MianliWang/pietto/actions/runs/47405077146), push/main attempt 1, completed with success in about 19.8 minutes and passed all 43 jobs; no Gate 2 or natural CI on the release path failed (PL.137). From 19:28:56Z to 19:29:28Z on 2026-12-04 the lead's release script (PL.137) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.3) with `pietto-0.2.3-py3-none-any.whl`, `pietto-0.2.3.tar.gz` and `SHA256SUMS`, and uploaded the wheel and the sdist to PyPI, which lists them at 19:29:11Z and 19:29:13Z; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. `SHA256SUMS` lists the wheel's SHA-256 `5c2da5bfd50b3164414a39a789ebc3f6853bf15558187a8f11da9e07c3ff6ac2` and the sdist's `4229cc733eee6804b6ca22e2ad816c77d0753d06f42ca6e58e66dfb796b04574`, the anchor of the Rust stage's reference (the [compatibility policy](spec/compatibility-policy-v1.md#the-reference)). The read-back the lead then ran through a lane passed (PL.137). `0.2.3` carries all the work published on `main` after `0.2.2`, Phase81, JF's J2 and J3 and Phase82 among it, and freezes within `0.2.x` what the [compatibility policy](spec/compatibility-policy-v1.md) states; the owner's conditional pre-authorization of 2026-12-02 (PL.124 (3) as PL.127 reads it, PL.135; see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its breaking changes against `0.2.2`, its changes, new refusals and known limitations. The published `0.2.2` public alpha comes from the release commit `83e5dcd761f98f5dca68e965594b42c41c910123` (tag `v0.2.2`, tag object `6f0044188f4524a471479d9126c2f75f64e07001`), which follows the other commits of its release batch on the published head `65c22852` (PL.85) and changes only version owners and documentation. The 41 commits of that batch were fast-forward pushed as one batch on `65c22852` on 2026-11-27 at 10:51:58Z. Their Python 3.13 Gate 2 on tree `25b7078e9ca5cf018b400752315dcb96cb03cc2d` passed 36,218 tests with 179 skips (20 workers; pytest 617.70 s, 664.3 s in all), its package smoke and the six interop consumers passed, the `sqlite_file` route's tests run with the `arrow` extra passed 81 with none skipped and the DuckDB extra start passed 309 tests, and [natural exact-head CI `45985686662`](https://github.com/MianliWang/pietto/actions/runs/45985686662), push/main attempt 1, completed with success at 11:32:24Z and passed all 21 jobs; three earlier Gate 2 runs on earlier trees of the batch are kept and do not count, and MC.16's full target receipts passed, PostgreSQL's on the host on that tree before its Gate 2 and MySQL's in that CI's `Target mysql` job (PL.97). From 15:45:17Z to about 15:46:27Z on 2026-11-27 the lead's release script (PL.97) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.2) with `pietto-0.2.2-py3-none-any.whl`, `pietto-0.2.2.tar.gz` and `SHA256SUMS`, and uploaded the wheel and the sdist to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. The read-back the lead then ran through a lane passed (PL.97). `0.2.2` carries all the work before Phase81 (PL.55): batch 2 and the interop relief, the first tiers of SQLite B2 and DuckDB B2 and DuckDB B2's second tier, the closure of the editor core work package E-C, the pure verifier repair, JF's J1, the existing-defect repairs that PL.13 (b) admits, and the MySQL catch-up work package MC with E4B, the part of C04's E4 that MC.04 left to the owner's plan (PL.64, PL.85); the owner's release authorization of 2026-11-16 (PL.56, PL.84, PL.96; see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its breaking changes against `0.2.1`, its changes, new refusals and known limitations. The published `0.2.1` public alpha comes from the release commit `f82bb79ec5a96cb2351457c8ffc3399a83682aff` (tag `v0.2.1`, tag object `63a363e90442704e124a8d839b588fb5ee250c72`), which follows the other commits of its batch on the published `0.2.0` head `22046a4f` (PL.43) and changes only version owners and documentation. The 22 commits of that batch were fast-forward pushed as one batch on `22046a4f` on 2026-11-15 at 15:44:49Z. Their Python 3.13 Gate 2 on tree `2efa289e5949485946f8f3db3d0f103aa02c4ca3` passed 30,919 tests with 65 skips (20 workers; pytest 493.94 s, 546.2 s in all), its package smoke passed and the DuckDB extra start passed 92 tests, and [natural exact-head CI `43731590999`](https://github.com/MianliWang/pietto/actions/runs/43731590999), push/main attempt 1, completed with success at 16:07:46Z and passed all 21 jobs; an earlier Gate 2 on the tree before the batch audit's fixes is kept and does not count (PL.46). From 20:59:40Z to about 21:00:53Z the lead's release script (PL.46) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.1) with `pietto-0.2.1-py3-none-any.whl`, `pietto-0.2.1.tar.gz` and `SHA256SUMS`, and uploaded the wheel and the sdist to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. The read-back the lead then ran through a lane passed (PL.46). `0.2.1` carries the leftovers of Phase80 and earlier: the fixes that the external audit of `0.2.0` and the project's own review found, the MySQL `Float` `same_value` in a JOIN `on` that D77.77's experiment qualified, the interop guidance and the documentation and record slices that PL.43 lists; the owner's release authorization of 2026-11-15 (PL.42, PL.45; see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its breaking changes against `0.2.0`, its changes, new refusals and known limitations. The published `0.2.0` public alpha comes from the release commit `51003154e668ef69f7093752fc960a1543996366` (tag `v0.2.0`, tag object `bb785de9e0f23f1e70fa31cb5e423922c4d26562`), which follows Phase80's completion audit, the D80.08 repair, the Phase79 record and the decision rows of the second `0.2.0` push (PL.35) and changes only version owners and documentation. The five commits of that push were fast-forward pushed as one batch on `94b4097a` on 2026-11-14 at 23:31:39Z. Their Python 3.13 Gate 2 on tree `8b0a92512d808b9c6354b24b03b06010dd9aff5e` passed 30,779 tests with 65 skips (20 workers; pytest 491.87 s, 545.2 s in all), its package smoke passed and the DuckDB extra start passed 92 tests, and [natural exact-head CI `43653683641`](https://github.com/MianliWang/pietto/actions/runs/43653683641), push/main attempt 1, completed with success at 23:52:17Z and passed all 21 jobs. From 04:05:41Z to 04:06:54Z on 2026-11-15 the lead's release script (PL.37) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.0) with `pietto-0.2.0-py3-none-any.whl`, `pietto-0.2.0.tar.gz` and `SHA256SUMS`, and uploaded the wheel and the sdist to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. The read-back the lead then ran through a lane passed, with the first CPython 3.12.13 install passing only on its retry (PL.37). `0.2.0` carries Phase78 SQLite B1, Phase79 DuckDB B1 only (PL.33) and Phase80 `pietto.interop` with its extras, beside the Phase77 follow-up that refuses a PostgreSQL R2 first page R2 does not read (D77.80); the owner's release authorization of 2026-11-14 (PL.31, PL.36; see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its breaking changes against `0.1.12`, its changes, new refusals and known limitations. The published `0.1.12` public alpha comes from the release commit `cfafcef3d039004d9d17f39b9304f500e65432b9` (tag `v0.1.12`, tag object `7b77c80b5849e5bb375013760c7ee67cd6046b86`), which follows S26 (`0928aac0`) and the Phase77 completion audit (`50b9c937`) on `e18d3673` and changes only version owners and documentation. The three commits were fast-forward pushed as one batch on 2026-11-14 at 13:35:30Z. Their Python 3.13 Gate 2 on tree `97a643155f08e31287490849c923a94d4edab63b` passed 30,457 tests with 42 skips (20 workers; pytest 639.46 s, 720.4 s in all) and its package smoke passed, and [natural exact-head CI `43600539878`](https://github.com/MianliWang/pietto/actions/runs/43600539878), push/main attempt 1, completed with success at 13:52:59Z and passed all 21 jobs. From 13:54:04Z to 13:55:16Z the lead's release script (PL.29) pushed the tag, published the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.1.12) with `pietto-0.1.12-py3-none-any.whl`, `pietto-0.1.12.tar.gz` and `SHA256SUMS`, and uploaded the wheel and the sdist to PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. Under PL.21, `0.1.12` carries Phase77's remaining slices with its `now()` slices, the Wave A work package (D77.35, D77.36) and the PL.23 repairs; the owner's release authorization of 2026-11-14 (PL.27; see the [decision record](decisions.md)) covers its publication. The [release notes](release-notes.md) list its changes, new refusals and known limitations. The published `0.1.11` public alpha comes from the release commit `d03d6e4b4928e798b3f3704bc2c654e6eaa0c176` (tag `v0.1.11`), whose parent is `4ef90859`, the head of the repairs published before the cut, and which changes only version owners and documentation. It was fast-forward pushed alone on `4ef90859` on 2026-11-13 at 05:47:08Z, by the lead's ledger, which the creation of its natural CI at 05:47:09Z corroborates. Its Python 3.13 Gate 2 on tree `758f7e1cfc103a53102507ea69f536561829b09d` passed 27,758 tests with 41 skips (20 workers; pytest 313.10 s, 366.2 s in all), and [natural exact-head CI `43374277909`](https://github.com/MianliWang/pietto/actions/runs/43374277909), push/main attempt 1, completed with success at 06:01:31Z on 2026-11-13 and passed all 21 jobs. That Gate 2's package smoke stopped with exit 1 on a wrong `--dist-dir` argument and is kept; the package smoke of the Gate 2 on tree `a3b7ab7c`, which built the published wheel and sdist, passed, and that tree differs from `758f7e1c` only in `docs/execution.md` and `docs/release-notes.md`, which neither the wheel nor the sdist contains. From 08:21:46Z to 08:23:04Z that day the lead published it under PL.22 (PL.26): the annotated tag `v0.1.11`, the versioned GitHub pre-release with the wheel, the sdist and `SHA256SUMS`, and the wheel and sdist on PyPI; each file downloaded back from GitHub and from PyPI was byte-identical to the file uploaded. Under the owner answers PL.21 and PL.22 of 2026-11-13 (see the [decision record](decisions.md)), `0.1.11` carries Phase76 and the work published before its cut: the Phase77 repairs, the Phase77 dependency maintenance and the editor work package; Phase77's remaining slices continue into `0.1.12`; its release notes list its changes, new refusals and known limitations. The published `0.1.10` public alpha comes from the release commit `8e7c43f1852b2c26318b3217268a1f7416f44965` (tag `v0.1.10`), the last commit of Phase75 batch 2, whose parent is the Phase75 S10 audit commit `ba2514a3` and which changes only version owners and documentation; its natural exact-head CI `42343772631` attempt 1 accepted all 21 jobs, the versioned GitHub pre-release carries its accepted wheel and sdist, and the owner uploaded them to PyPI with the owner's own token, where the lead's read-only check (files byte-equal to the accepted build, metadata and description, fresh installs on CPython 3.12 and 3.13, the README quick start and the upgrade from `0.1.9`) passed 12 of 12 checks. Under the owner decisions D73.15, D74.14 and D75.16 and the owner answer of 2026-11-07 (see the [decision record](decisions.md)), `0.1.10` is one release of Phase73, Phase74 and Phase75; its release notes list its changes, new refusals and known limitations. The published `0.1.9` public alpha comes from the release commit `bca733bbd18ef08cdf5a794ae3c0bbc3f1a85b33` (tag `v0.1.9`), the last commit of Phase72 batch 2, whose parent is the Phase72 closeout documentation commit and which changes only version owners and documentation; its natural exact-head CI `42090026718` attempt 1 accepted all 19 jobs, and the versioned GitHub pre-release and PyPI carry its accepted wheel and sdist. Under the owner answer J23 of 2026-11-05, `0.1.9` is the Phase72 release: both Phase72 batches, with the formatter step `pietto fmt` and the header-line warning PIE-P1012; its release notes list its changes, new refusals and known limitations. The published `0.1.8` public alpha comes from the release commit `61b05586d508fd2491382a01d2b19b5a44f493f7` (tag `v0.1.8`), whose parent is `d654738f3c547e28177c21a25062eb817bf87ad5` (PMS-2) and which changes only version owners and documentation; its natural exact-head CI `41902865636` attempt 1 accepted all 19 jobs, and the versioned GitHub pre-release and PyPI carry its accepted wheel and sdist. Under the owner decision of 2026-11-04 (see the [decision record](decisions.md)), `0.1.8` is `main` at `d654738f` with only version and documentation changes: the post-`0.1.7` project-mode quality interlude, that is, its first batch `8cebe779` (PMS-3, EXD-5 and PE-09, part of PMS-6, and F5 and F7 except their residuals) and PMS-2 `d654738f`; it contains no Phase72 work. Its release notes list these changes and the known limitations that change. The published `0.1.7` public alpha comes from the release commit `4c8348a479351ff38f770b5826475cab701484a6` (tag `v0.1.7`), whose parent is the Phase71 S24 audit commit `59b26027` and which changes only version owners and documentation; its natural exact-head CI `41627328851` attempt 1 accepted all 19 jobs, and the versioned GitHub pre-release and PyPI carry its accepted wheel and sdist. Under the owner decision of 2026-11-03, `0.1.7` is `main` at `59b26027` with only version and documentation changes: Phase71 S04–S24 (batches B2–B8 and the S24 audit), which deliver one level of nested PostgreSQL results; the two project-emission interludes (`e169cb88`, `b56cb62e`); batch project emission (`a6a78c2b`); the single-file checked Int SUM repair (`61a4ce4e`); the project-mode fixes of the `0.1.6` audit (`81f0d3b5`), the let-alias refusal included; and the dependency maintenance `6ee4b2b0`; its release notes list these changes, the known limitations that remain and the new home of each one not fixed. The published `0.1.6` public alpha (from `bdb3f567`, tag `v0.1.6`) remains on the versioned GitHub pre-release and PyPI; historical `0.1.0`, `0.1.1`, `0.1.2`, `0.1.3`, `0.1.4`, `0.1.5`, `0.1.6`, `0.1.7`, `0.1.8`, `0.1.9` and `0.1.10` bytes remain unchanged. |
| Phase 55 | `COMPLETED` |
| Phase 56 | `COMPLETED` |
| Phase 57 | `COMPLETED` |
| Phase 58 | `COMPLETED` |
| Phase 59 | `COMPLETED` |
| Validation/Test Performance Optimization Interlude | `COMPLETED` |
| Phase 60 | `COMPLETED` |
| Phase 61 | `COMPLETED` |
| Phase 62 | `COMPLETED` |
| Phase 63 | `COMPLETED` |
| Slice 1 | `COMPLETED / PUBLISHED` |
| Slice 2 | `COMPLETED / PUBLISHED` |
| Slice 3 | `COMPLETED / PUBLISHED` |
| Slice 4 | `COMPLETED / PUBLISHED` |
| Slice 5 | `COMPLETED / PUBLISHED` |
| Slice 6 | `COMPLETED / PUBLISHED` |
| Slice 7 | `COMPLETED / PUBLISHED` |
| Slice 8 | `COMPLETED / PUBLISHED` |
| Slice 9 | `COMPLETED / PUBLISHED` |
| Slice 10 | `COMPLETED / PUBLISHED` |
| Slice 11 | `COMPLETED / PUBLISHED` |
| Slice 12 | `COMPLETED / PUBLISHED` |
| Slice 13 | `COMPLETED / PUBLISHED` |
| Slice 14 | `COMPLETED / PUBLISHED` |
| Slice 15 | `COMPLETED / PUBLISHED` |
| Slice 16 | `COMPLETED / PUBLISHED` |
| Validation/Test Performance Optimization Interlude II | `COMPLETED` |
| Interlude II Slice 1 | `COMPLETED / PUBLISHED` |
| Interlude II Slice 2 | `COMPLETED / PUBLISHED` |
| Interlude II Slice 3 | `COMPLETED / PUBLISHED` |
| Interlude II Slice 4 | `COMPLETED / PUBLISHED` |
| Phase 64 | `COMPLETED` |
| Phase 64 Slice 1 | `COMPLETED / PUBLISHED` |
| Unnumbered compilation-boundary repair | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 2 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 3 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 4 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 5 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 6 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 7 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 8 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 9 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 10 | `COMPLETED / PUBLISHED` |
| Phase 64 Slice 11 | `COMPLETED / PUBLISHED` |
| Phase 65 | `COMPLETED` |
| Phase 65 Slice 1 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 2 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 3 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 4 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 5 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 6 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 7 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 8 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 9 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 10 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 11 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 12 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 13 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 14 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 15 | `COMPLETED / PUBLISHED` |
| Phase 65 Slice 16 | `COMPLETED / PUBLISHED` |
| Phase 66 | `COMPLETED` |
| Phase 66 Slice 1 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 2 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 3 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 4 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 5 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 6 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 7 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 8 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 9 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 10 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 11 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 12 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 13 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 14 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 15 | `COMPLETED / PUBLISHED` |
| Phase 66 Slice 16 | `COMPLETED / PUBLISHED` |
| Phase 66 route | `N=16` |
| Phase 67 | `COMPLETED` |
| Phase 67 planning | `FROZEN / N67=16` |
| Phase 67 Slice 01 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 02 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 03 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 04 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 05 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 06 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 07 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 08 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 09 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 10 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 11 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 12 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 13 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 14 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 15 | `COMPLETED / PUBLISHED` |
| Phase 67 Slice 16 | `COMPLETED / PUBLISHED` |
| Phase 68 | `COMPLETED` |
| Phase 68 Slice 01 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 02 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 03 | `COMPLETED / PUBLISHED` |
| Validation Consolidation C01 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 04 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 05 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 06 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 07 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 08 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 09 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 10 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 11 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 12 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 13 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 14 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 15 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 16 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 17 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 18 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 19 | `COMPLETED / PUBLISHED` |
| Phase 68 Slice 20 | `COMPLETED / PUBLISHED` |
| Phase 68 route | `20 positions; COMPLETED` |
| Post-Phase68 Performance Interlude | `COMPLETED` |
| Interlude V | `COMPLETED` |
| Interlude V route | `N=3` |
| Interlude V Slice 1 | `COMPLETED / PUBLISHED` |
| Interlude V Slice 2 | `COMPLETED / PUBLISHED` |
| Interlude V S2 performance outcome | `MEASURED_GAIN` |
| Interlude V Slice 3 | `COMPLETED / PUBLISHED` |
| CI remaining-tail maintenance R1 | `COMPLETED / PUBLISHED` |
| PostgreSQL refinement-page JIT predecessor | `COMPLETED / PUBLISHED` |
| Parallelism interlude | `COMPLETED` |
| Phase69 | `COMPLETED / PUBLISHED`; S01–S21 closed at `177c2e18`, natural exact-head CI `38342155897` attempt 1 accepted all required consumers |
| Post-Phase69 inserted phase and maintenance | `COMPLETED / PUBLISHED`; failed first head `8dcc610c` preserved; repair child `de887b62`, natural exact-head CI `38489278446` attempt 1 accepted all required consumers |
| Phase70 | `COMPLETED / PUBLISHED`; 25 actual slices, including `0.1.3` at `6ac82d68` with natural CI `38809622132` (19/19 jobs, 36 artifacts); under the [S20 closure rule](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/completion-audit.md#closure-rule-and-write-boundary) the S20 audit commit `51cac2ab` passed natural exact-head CI `38844191993` attempt 1 |
| Phase71 | `COMPLETED / PUBLISHED`; the [24-Slice route](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slices.md) (capacity 25) was locked by `6e9d7be6` with natural exact-head CI `40250919248` attempt 1 accepting all 19 required jobs. Batch B1 ([S01](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-01.md), [S02](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-02.md), S03), bound to the combined candidate `9511f13563d0` as its baseline, is `COMPLETED / PUBLISHED`: its three slice commits were fast-forward pushed together, and natural exact-head CI `40770576938` attempt 1 on the batch head `8e0a77d8` accepted all 19 jobs. Under the owner decision of 2026-10-30, B1 is the only part of Phase71 in `0.1.6`, and the Phase71 completion release is `0.1.7`. Batch B2 ([S04](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-04.md), [S05](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-05.md), [S06](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-06.md), [S07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-07.md)), built on the `0.1.6` release commit `bdb3f567`, is `COMPLETED / PUBLISHED`: its four slice commits and the project-mode fixes of the `0.1.6` audit were fast-forward pushed together, and natural exact-head CI `41128410841` attempt 1 on the batch head `81f0d3b5` accepted all 19 jobs. Batch B3 ([S08](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-08.md), [S09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-09.md), [S10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-10.md), [S11](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-11.md)), built on `main` at `81f0d3b5` (batch B2 and the project-mode fixes of the `0.1.6` audit), is `COMPLETED / PUBLISHED`: S08 `d1048d4e`, S09 `20f02afc`, S10 `21205d65` and S11 `c6ae07ab` were fast-forward pushed together; natural exact-head CI `41153438678` attempt 2 on `c6ae07ab` (tree `88e19f85`) accepted all 19 jobs. Attempt 1 remains failed after an artifact-upload `ECONNRESET`; the owner explicitly authorized the full second attempt. B8 S22/S23 is published at `28dc36fdd54b90d406e07a4e82d3c10c2bad5e35` (tree `b0b8b21e036356afd82e77a8bf90e13f555aa0ef`), natural CI `41518702589` attempt1,19/19. Under the [S24 closure rule](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slice-24.md#closure-rule-and-write-boundary), the ordinary S24 audit commit `59b26027f2fecd0b99fd877e2e8f3beb94b2f2b3` (tree `347078b99e361231ab1d95dd5c8cc3daeaee7820`) passed natural exact-head CI `41543143863` attempt 1 on all 19 jobs, which closes Phase71 with S01–S24 and activates the [Phase72 handoff](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/phase72-handoff.md). Its completion release is `0.1.7` |
| Phase71 runner acceptance bootstrap | `PUBLISHED` (D71.10, D71.12); failed first head `57c9b2d3` preserved (natural CI `40284372640` attempt 1 failed 9 of 19 jobs); repair child `ad7baf65`, natural exact-head CI `40288345888` attempt 1 succeeded on all 19 jobs. The recorded bootstrap binds the acceptance rule bytes of `ad7baf65`, and `9511f135` changed one of them (`scripts/ci_validation.py`), so the bootstrap rejects every successor of `9511f135`, including B1 and the post-Phase70 correction batch; the bounded Teach split described under [validation runner acceptance](development.md#validation-runner-acceptance) is not usable for them. On 2026-10-27 the owner decided not to change the runner acceptance mechanism for now (no new markers and no new bootstrap), so authoritative validation of B1 and later batches runs on the integration host only |
| Post-Phase70 correction batch | `COMPLETED / PUBLISHED`; the correction `7d72af64` and the test-harness fix `1de5d87a` on top of B1 were fast-forward pushed together, and natural exact-head CI `40902926684` attempt 1 on the batch head `1de5d87a` accepted all 19 jobs; the dependency maintenance `ddd6609e` that followed passed natural exact-head CI `40919296103` attempt 1 on all 19 jobs |
| MySQL single-file parity and ADBC maintenance | `COMPLETED / PUBLISHED`; the MySQL single-file parity commit `06d18554` passed natural exact-head CI `40970684057` attempt 1 on all 19 jobs, and the ADBC 1.13.0 dependency maintenance `5031a7fb` that followed passed natural exact-head CI `40974976408` attempt 1 on all 19 jobs |
| Project-emission interlude | `COMPLETED / PUBLISHED`; The first project-emission interlude is published at `e169cb88f17d54234a96fc275766cb0995a2be37` (tree `43efe9fd355213b74b3061a51c3356abd9004303`); natural exact-head CI `41200621631` attempt 1 accepted all 19 jobs. |
| Phase71 batch B4 | `COMPLETED / PUBLISHED`; B4 (S12 with AC-F7, S13 and S17) is published at `9df0003f020c0d5e61fb32e4528cfd20d9125142` (tree `fa5e45c8c794207a360b3a195474e738ac2f49e9`); natural exact-head CI `41272976489` attempt 1 accepted all 19 jobs. The midpoint S/H/L/K/Q review passed. Its CI health has insufficient comparable history and a WATCH screen, so it authorizes no scheduler changes. |
| Batch project emission | `COMPLETED / PUBLISHED`; The batch-emission interlude is published at `a6a78c2bde3f84290ee41e8b159f7690a5a593f4` (tree `934c7ca1bc08c138fcc5a4cefa647f781356248c`); natural exact-head CI `41285328101` attempt 1 accepted all 19 jobs. |
| Second project-emission interlude | `COMPLETED / PUBLISHED`; published at `b56cb62ed3be8ede44561d74a825fde3a53b116b` (tree `22165d89fb383f407967801193f039abcdceea68`); natural exact-head CI `41297066141` attempt 1 accepted all 19 jobs. |
| Single-file checked Int SUM repair | `COMPLETED / PUBLISHED`; The single-file checked Int SUM repair is published at `61a4ce4e05c190ea49e2eb93afd31e6fbdee7e29` (tree `da72b5412f4ecb087c508b9bd8204bf811a6e955`); natural exact-head CI `41362408512` attempt 1 accepted all 19 jobs. |
| Phase71 batch B5 | `COMPLETED / PUBLISHED`; B5 (S14–S16) is published at `305ab2c802258c2b3e932ccf236481dfc0e0034e` (tree `6e335432490b8c7a64501519376c6dbfa59ec3cd`); natural exact-head CI `41390632023` attempt 1 accepted all 19 jobs. |
| Phase71 batch B6 | `COMPLETED / PUBLISHED`; B6 (S18/S19) is published at `b9a50b23fc19c9ac096224b8449a1d6387dee2a8` (tree `54bd20a86acf7ba8ecb3205649c4fa46d1718e36`); natural exact-head CI `41420591084` attempt 1 accepted all 19 jobs. |
| Phase71 batch B7 | `COMPLETED / PUBLISHED`; S20/S21 are published at `1440878114b5b5a61709ad170202bbf5939634f1` (tree `7eaf46704d925d1852c55e0b23f6d6ccaea3f17a`); natural exact-head CI `41485998460` attempt 1 accepted all 19 jobs. |
| Phase71 batch B8 | `COMPLETED / PUBLISHED`; `28dc36fdd54b90d406e07a4e82d3c10c2bad5e35` / tree `b0b8b21e036356afd82e77a8bf90e13f555aa0ef`, natural CI `41518702589` attempt1,19/19; exact candidate package and final-health/profile review accepted. |
| Project-mode quality interlude | `COMPLETED`; its first batch (PMS-3, EXD-5 and PE-09, part of PMS-6, and F5 and F7 except their residuals) is published at `8cebe7798eb4ecf49f68d3655f133ffe2c115b49` (tree `357eeaa47593799bbce67a9fb8a9c0f7c7cce480`); natural exact-head CI `41766849826` attempt 1 accepted all 19 jobs. PMS-2, the interlude's last item (owner decision of 2026-11-04), is published at `d654738f3c547e28177c21a25062eb817bf87ad5` (tree `7bb91968de22bf9899af8c6090f357b213a7e589`); natural exact-head CI `41875352347` attempt 1 accepted all 19 jobs. Both are listed in the [0.1.8 release notes](release-notes-archive.md#project-mode-quality-public-alpha-release-notes--018); its changes ship in `0.1.8`. Sharing functional-dependency structure across JOIN steps (PMS-6) is not adopted now; the owner made it a later ARCHITECTURE_DECISION. |
| Phase72 batch 1 | `COMPLETED / PUBLISHED`; eight commits on the `0.1.8` release commit `61b05586`, from `4d3e62dc` (the `0.1.8` publication record) through `pietto fmt` `8f4d7020`, `concat` `9088d0a3`, `same_value` and always-None numbers `9f364198`, JOIN aggregates `d0d30f76`, `Float` row equivalence `ec0af9e5` and `stddev` `55dd2a4e` to the release notes `2fc9c427d8dd83a58cd6bfcb637b63dfd8fada4b` (tree `6ce654b66936774b05b0251964065027ef047308`), were fast-forward pushed together; natural exact-head CI `42000149840` attempt 1 accepted all 19 jobs. Two earlier Gate 2 runs of the batch failed and remain recorded. |
| Phase72 | `COMPLETED / PUBLISHED` under its [completion audit](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-72/completion-audit.md): batch 2 (the backward asof JOIN, the PIE-P1012 header warning, the batch-2 code and documentation, the whole-tree test reorganization, the acquisition consolidation, the audit and the `0.1.9` release commit) was fast-forward pushed as eleven commits ending at the release commit `bca733bbd18ef08cdf5a794ae3c0bbc3f1a85b33` (tree `161769de93428fcbd11b134a50b0d2134bc37a33`); natural exact-head CI `42090026718` attempt 1 accepted all 19 jobs. Gate 1 is in the [decision record](decisions.md#phase72--owner-decisions-2026-11-04-and-2026-11-05). The eight must-do items (D-11, D-12, F2, `concat`, `stddev`, the `Float` value contract, `same_value` and the backward asof JOIN) are admitted; multi-level collections stay unsupported. The [Phase73 handoff](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-72/phase73-handoff.md) carries the deferred decision points and follow-ups. |
| Phase73 batch 1 | `COMPLETED / PUBLISHED`; the route publication `c12d7d2b` and S01–S05 (the two-level route `882174f0`, conditional aggregates `58771344`, nested keys `18dce679`, `max`/`min` `c07819b5`, `lpad`/`add_months`) were fast-forward pushed together as six commits ending at `ac4d18ae017293c1ab4c14dd969bb8e4df9ce2c1` (tree `0c073795018d11a5caf9c352cc7a00d622c9d3b9`); natural exact-head CI `42148220359` attempt 1 accepted all 19 jobs. |
| Phase73 batch 2 | `COMPLETED / PUBLISHED`; S14, S16, S17, S15, S08, S09, S10, S11 and S07 were fast-forward pushed together as nine commits on the Windows CI maintenance `e961ddb6`, ending at `3caa5e6c4aa61417c60c21d1e2a669a9ef3c923b` (tree `3f6f6d9434eae7653b7152026007c1c5ccaee1f4`); natural exact-head CI `42232536210` accepted all 21 jobs. S14 carries the one compiled `VERSIONS` change of the phase. |
| Phase73 | `COMPLETED / PUBLISHED` under its [completion audit](phases/phase-73/completion-audit.md): batch 3 (the Windows `ctime` test parameter, S06, S02P, the single-file MySQL conditional count, one shared node walk per parsed script, S12 and the audit) was fast-forward pushed as seven commits ending at `b148fdeee68f563a3e759c7121a1eaee72a9632c` (tree `0f12d466c6392479966d9f5ac4403abaecf24040`); its natural exact-head CI `42272513354` failed only on Windows 3.12, in one test that forced a comparable `ctime`. That head is kept and was not rerun; its repair child `37143dcb00694ad5b7e23a1f4e928ecafa23b185` (tree `d93f939363d335b4fa4f38812597ac185eb25849`), which runs that case on POSIX only, passed natural exact-head CI `42277807557` attempt 1 on all 21 jobs. Gate 1 is D73.01–D73.19 in the [decision record](decisions.md#phase73--owner-decisions-2026-11-05), and the [route](phases/phase-73/route.md) has 17 slices plus the S02P follow-up. T-K and T-G are delivered; every new MySQL form without a passing two-database run is refused. Phase73 ships in `0.1.10` together with Phase74 and Phase75, after Phase75 closes, with separate approval (D73.15). The [Phase74 handoff](phases/phase-73/phase74-handoff.md) carries the MySQL catch-up items, the deferred decision points and the follow-ups. |
| Phase74 batch 1 | `COMPLETED / PUBLISHED`; the route publication and S01–S06 (def import and export, relationship import and export, table and query rows, MySQL UUID ordering, MySQL aggregates with `Float` ORDER BY and `Bool` `max`/`min`, the asof JOIN on MySQL) were fast-forward pushed together as seven commits on `37143dcb`, ending at `ef29b423bf20cedee984d42eaed455968ae63b9f` (tree `8b801001cb9ebc7a39d7be6ef62fe2bd0252a035`); natural exact-head CI `42298363606` attempt 1 accepted all 21 jobs. |
| Phase74 | `COMPLETED / PUBLISHED` under its [completion audit](phases/phase-74/completion-audit.md): batch 2 (S09 `variance`, `pvariance` and `pstdev`, S10 `count_distinct(a, b, ...)`, S11 `all` and `any` over a group, S12 `first` and `last`, the S04 follow-up that opens MySQL project `min` and `max` of a `Timestamp` or `Date`, S07 the two-module example and the acquisition consolidation, and the audit S08) was fast-forward pushed as seven commits on `ef29b423`, ending at `24645b36afa0dce61c1ceaae2be496bdd9366d3d` (tree `22b2b05a04158a7a17b79479c73a05ee41fda8a6`); natural exact-head CI `42316298753` attempt 1 accepted all 21 jobs. Gate 0 binds `main` at `37143dcb`, Gate 1 is D74.01–D74.16 in the [decision record](decisions.md#phase74--owner-decisions-2026-11-05-and-2026-11-06), and the [route](phases/phase-74/route.md) has 12 slices. 74-A and 74-B are delivered; every MySQL form without a passing two-database run is refused and listed in the release notes. Compiled `VERSIONS` stays `(7, 1, 7, 1)` (D74.15). Phase74 ships in `0.1.10` together with Phase73 and Phase75, after Phase75 closes, with separate approval (D74.14). The [Phase75 handoff](phases/phase-74/phase75-handoff.md) carries the MySQL items, the deferred decision points and the follow-ups. |
| Phase75 batch 1 | `COMPLETED / PUBLISHED`; the route publication and S01–S07 (the relation column view, the Python compile API, `fmt --project`, the header-line refusal, the `emit-sql --help` batch form with the capability page and the D8 hints in two commits, editor partial analysis and `pietto lsp`) and the Phase74 follow-up for a false PIE-S2315 were fast-forward pushed together as ten commits on `24645b36`, ending at `ff1aa71389cacf6eb43ed5c94df53246f7f84eae` (tree `db2fbbaadd2a6c8365c6ee40ecd6466a2a0613d6`); natural exact-head CI `42333099891` attempt 1 accepted all 21 jobs. The VS Code acceptance with the owner's extension passed on the batch-1 candidate before the push. |
| Phase75 | `COMPLETED / PUBLISHED` under its [completion audit](phases/phase-75/completion-audit.md): batch 2 (S08 one fmt spelling, S09 the second whole-tree test pass and the acquisition consolidation, the `module` field of the column view's `enum` and `shape` types, the audit S10 and the `0.1.10` release commit) was fast-forward pushed as five commits on `ff1aa713`, ending at the release commit `8e7c43f1852b2c26318b3217268a1f7416f44965` (tree `dceca22cc2ae0c1a5dabfb7d047d59d283912996`); natural exact-head CI `42343772631` attempt 1 accepted all 21 jobs; Gate 0 binds `main` at `24645b36`, Gate 1 is D75.01–D75.18 in the [decision record](decisions.md#phase75--owner-decisions-2026-11-05-to-2026-11-07), and the [route](phases/phase-75/route.md) has 10 slices. The column view, the compile API, `fmt --project`, `pietto lsp` and editor partial analysis are alpha surfaces until the Phase82 freeze; the VS Code acceptance with the owner's extension passed again on the batch-1 head. Phase75 changes no SQL output, grammar, IR or compiled record; `VERSIONS` stays `(7, 1, 7, 1)` (D75.17). Phase75 ships in `0.1.10` together with Phase73 and Phase74 (D75.16). The [Phase76 handoff](phases/phase-75/phase76-handoff.md) carries the deferred decision points and the follow-ups. |
| Phase76 | `COMPLETED / PUBLISHED` under the [completion audit](phases/phase-76/completion-audit.md). B1 is published at `87668dc1946986cc84cf60fcccab68abf8bc5418`, tree `c10c5d016f19957c1c34e1d21c462e6d0c9a1bd2`, with natural CI `42422096727` (21/21). B2 carries S04/S05/S08–S12 as seven commits ending at `f8ccd2c44a2d9adf431a496bd9bbae037783176f`, tree `460e3e135d1dcb0b926928bc2632a889410f258a`; its Python 3.13 Gate 2 passed 27,593 tests with 41 skips, and [natural exact-head CI `42489408515`](https://github.com/MianliWang/pietto/actions/runs/42489408515), push/main attempt 1, passed all 21 jobs. The ten final-CI profile nodes and independent analysis closed on 2026-11-08; retained performance follow-ups enter Phase77 planning. Core `0.1.11` releases Phase76 with the work published before its cut (PL.21); no tag or package upload is part of these batches. |
| VS Code extension | The independent extension's repository `main` is at x-01 [`3ee304f5f41ad9c52cf3ce1a240c6846875e80dd`](https://github.com/MianliWang/pietto-vscode-extension/commit/3ee304f5f41ad9c52cf3ce1a240c6846875e80dd) (tree `4167b596`), which syncs its language lists to the grammar after the header rule's removal: the lead's one sync push (PL.101 (4) (b)), fast-forward on `3487d9a1` at 16:47:51Z on 2026-12-04. Its [CI run `47379975442`](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/47379975442), push attempt 1, ran from 16:47:54Z to 16:51:38Z and passed all 7 jobs, its tests with Pietto `0.1.10` to `0.2.2` and its `windows` job; it has no `0.2.3` cell, as the [support matrix](spec/support-matrix-v1.md) states, and x-01 is neither tagged nor a new Marketplace version. Before it, `3487d9a1`, Phase81's one push of the extension on `680e4a72` on 2026-11-28, added cores `0.1.12` to `0.2.2` and a Windows job to its CI, and its CI `46095112598` passed ([P06 record](phases/phase-81/route.md#p06-record)). The extension's `0.4.0` is published at [`680e4a72e3a837633148a2073353f0bdd538a683`](https://github.com/MianliWang/pietto-vscode-extension/commit/680e4a72e3a837633148a2073353f0bdd538a683), two commits on `89fe4b2`, X4 (EX.05: the documentation of the editor features of Pietto `0.1.11`, host tests that run the step of each feature only when the server announces its capability, and a CI job with Pietto `0.1.11` beside `0.1.10`) and the `0.4.0` release commit, which the lead fast-forward pushed to the extension's `main` on 2026-11-13 at 12:56:05Z by the lead's ledger, which the creation of its CI at 12:56:07Z corroborates; the release commit and the VSIX answer the owner's request in the chat at about 09:35Z that day for the files of a new Marketplace version, the step that EX.06 left to the owner. Its [CI run `43429333874`](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/43429333874), push attempt 1, completed with success at 12:57:41Z and passed both jobs, with Pietto `0.1.10` and `0.1.11`. `0.4.0` carries X0, the language server's navigation in the documentation, X1, MySQL and project module SQL preview, and X3, quick fixes by diagnostic code and a restart on configuration changes (EX.03); the Pietto Models view X2, a read-only alpha column tree over the relation column view, and the target diagnostics T1, off by default (EX.04), which reached the extension's `main` as `89fe4b2` on 2026-11-12 (CI run `43194826688` passed); and X4. With Pietto `0.1.11` it turns on the hover, definition, outline, workspace symbols, import links, formatting and completion that the server announces, and `0.1.10` stays its minimum. The repository's `docs/verification.md` records the local runs of that head with Pietto `0.1.11` and `0.1.10` from PyPI. The owner uploaded the VSIX built from that head, `pietto-vscode-extension-0.4.0.vsix`, 544,883 bytes, SHA-256 `b8f6081bce515c2fee1b6da7ed8071a3780c2f2457802212f497d8dc59402bc0`, to the Marketplace and reported at about 13:05Z that the Marketplace was verifying it; on 2026-11-15 the owner reported that the Marketplace review had approved it, without giving the time of the approval (PL.48). No tag is part of `0.4.0`. Before it, the `0.3.0` code at [`e61444f90e3f426557fd805b66e3d75e20b55e5a`](https://github.com/MianliWang/pietto-vscode-extension/commit/e61444f90e3f426557fd805b66e3d75e20b55e5a) gave read-only single-file PostgreSQL SQL preview; the editor-navigation host acceptance below ran with an unpublished change to the extension's documentation and host tests. On 2026-11-12 at 07:42:24Z the lead fast-forwarded the extension's `main` from `e61444f` to [`041797eb590761ec5a4497c4c21fbf528e12ea25`](https://github.com/MianliWang/pietto-vscode-extension/commit/041797eb590761ec5a4497c4c21fbf528e12ea25) (EX.03): X0, X1, X3 and the repository's first CI workflow, whose run `43177240673` passed. |
| Dependency maintenance | `COMPLETED / PUBLISHED` (M77.01, and PL.107 after `0.2.2`): the extras pin PyArrow `26.0.1`, Psycopg/Psycopg-binary `3.3.9` and NumPy `2.5.5`; `0.1.11` to `0.2.2` select Psycopg `3.3.8`, and `0.2.0` to `0.2.2` NumPy `2.5.4`. After `0.2.2`, fresh local runs with Psycopg `3.3.9` passed PostgreSQL TLS 18/18 and the remaining PostgreSQL lifecycle cases with owned cleanup, and the NumPy interop cells passed with `2.5.5`; the MySQL witness was not rerun, as PyArrow and `mysql-connector-python` did not change. The batch's Python 3.13 Gate 2 passed, and [natural exact-head CI `46192781915`](https://github.com/MianliWang/pietto/actions/runs/46192781915) passed on its pushed head `90333319`. That head is the repair child of the batch head `a5f58c66`, whose own [natural exact-head CI `46180291647`](https://github.com/MianliWang/pietto/actions/runs/46180291647) failed only in Qualified 3.13; `a5f58c66` is kept and was not rerun, and `90333319` gave that job an ext4 filesystem of its own. Under M77.01, fresh local maintenance runs with PyArrow `26.0.1` and Psycopg `3.3.8` passed the six-case MySQL native witness, PostgreSQL TLS 18/18 and the remaining PostgreSQL lifecycle cases with owned cleanup, plus independent package smoke; nested results and the other column types were not rerun with the new pins (see the [execution guide](execution.md)). The maintenance/editor batch (D77.04) was fast-forward pushed on 2026-11-10 as three commits on `f8ccd2c4`: `befa5de8` (this maintenance), `6a1eb9c9` (editor navigation) and `ab972f36` (the Phase77 route and continuation records), ending at `ab972f362c433b234a74f542c5d274d22c8cdeae` (tree `821be1ccf7bb6f3e14b8d00d80f1f30d3cc087fe`). Its Python 3.13 Gate 2 on that exact tree passed 27,637 tests with 41 skips, and [natural exact-head CI `42831340276`](https://github.com/MianliWang/pietto/actions/runs/42831340276), push/main attempt 1, passed all 21 jobs. D77.04's record of this publication is the second commit of the next pushed batch: it directly follows that batch's validator cap commit (D77.17), and both reach `main` in one push. These results open no Phase77 product form. |
| Editor navigation | `COMPLETED / PUBLISHED` (ED.01–ED.02): hover and go-to-definition for resolved type and `from` references, and top-level document symbols, through [standard LSP](editor-lsp.md); a module keeps its facts when another module has an error, and a request waits for its document's pending analysis. Fresh checks on the batch tree passed 293 focused editor and documentation tests, 41 goldens, package smoke, 27/27 extension Node tests and development and installed-VSIX VS Code 1.145.2 host acceptance (14 passed, including a one-shot outline request right after an edit, and one optional old-Python skip each). It is published as `6a1eb9c9` in the maintenance/editor batch ending at `ab972f36`, with that batch's Gate 2 and natural exact-head CI `42831340276` (see Dependency maintenance); no release or Marketplace upload is claimed. |
| Phase77 Gate 1 batch | `COMPLETED / PUBLISHED` (D77.06): the validator cap `13b4251b` (D77.17), the D77.04 publication record and the Phase77 Gate 1 record `39df132e`, the Gate 1 of E-C, Phase78, Phase79 and Phase80 `9e34742d`, and the refusal of MySQL project `Float` `/` and `%` without a crash `a503167f` were fast-forward pushed together on 2026-11-10 at 19:35Z as four commits on `ab972f36`, ending at `a503167f81b49089dc184fa5fe14422904e9bfc7` (tree `2dc31d43135845a32dff432c4c749ac1a5dc600a`). Its Python 3.13 Gate 2 on that exact tree passed 27,668 tests with 41 skips (20 workers; pytest 279.14 s, 335.2 s in all), and [natural exact-head CI `42886796164`](https://github.com/MianliWang/pietto/actions/runs/42886796164), push/main attempt 1, passed all 21 jobs. Its record is the documentation commit of the next pushed batch, the editor core EB1, which follows EB1's own M1, C1 and C2 commits; all four reach `main` in one push. |
| Editor core EB1 | `COMPLETED / PUBLISHED` (ED.03 M1, C1 and C2; ED.05 under D77.06's conditions): `pietto lsp` formats the open buffer as `pietto fmt` formats the same text, lists workspace symbols from the current analyses, and links each import path that the same analysis resolved to exactly one module, through [standard LSP](editor-lsp.md). M1's latency measurement and proposed budget are in [LSP editor facts v1](spec/lsp-editor-facts-v1.md). M1 ran on the shared integration host, not on the quiet host that the route's M1 check asks for (one-minute load 1.2 to 4.7); at the E-C midpoint, where the budget is recorded, the lead decides whether its figures suffice or a quiet host measures again. Local checks on the integration tree passed the focused editor, formatting, partial-analysis, packaging (`tests/test_release_packaging_smoke.py`, run against the source tree), layering and repository tests and both type checks. The connected-layer VS Code host check ran on the lane tree (the Gate 0 head `ab972f36` plus the lane's change), whose `_lsp.py`, `_editor_facts.py` and other C1 and C2 files are byte for byte this batch's, except a comment in `_project/check.py`, the percent-encoded and non-ASCII URI protocol test that this batch added after the check, and spec text that it revised after the check, through extension `e61444f`, `vscode-languageclient` 9.0.1 and the VS Code 1.145.2 test host on Linux/WSL, with draft host steps in a scratch copy. Across run4 the extension's canonical worktree kept its HEAD, status and diff, so its tracked files were unchanged, and no file outside its `.git` was newer than the run's start; the modification time of that `.git` directory had changed twice before run4, from sources not established. Its run4 passed 19 capability checks, failed none and skipped 4, each skip owned by a protocol test, and covered the URI spellings the client sent: `file` URIs, percent-encoded and non-ASCII paths included, and `untitled:` buffers. Formatting passed, narrowed: none of the run's 20 formatting answers had an edit that ends at a non-zero UTF-16 column, so only the protocol tests prove one. Workspace symbols and import links passed, narrowed: that a module the client opens then uses the client's URI cannot be told apart on a Linux client, which spells each such URI as the file URI, so only the protocol tests prove it, as they alone prove symbols kept without deduplication. With no completion provider yet (C5), VS Code's word suggestions appeared. The batch was fast-forward pushed on 2026-11-10 at 21:00:30Z as four commits on `a503167f`: `26748232` (M1), `25e3dd47` (C1), `4a664902` (C2) and `ae48f00a` (its candidate record), ending at `ae48f00ae253dcde81050548b69fc297aad2c3f0` (tree `4c5cc7c0e4347930946e92fffa1616de10cfbc12`). Its Python 3.13 Gate 2 on that exact tree passed 27,688 tests with 41 skips (20 workers; pytest 277.99 s, 327.2 s in all), and its editor batch checks passed the goldens, 313 focused tests, `uv build` and the offline wheel install smoke of `scripts/package_smoke.py`, including a round trip through the installed `pietto lsp`. [Natural exact-head CI `42900771741`](https://github.com/MianliWang/pietto/actions/runs/42900771741), push/main attempt 1, completed with success at 21:18:19Z and passed all 21 jobs. The surfaces are alpha until the Phase82 freeze; no release or Marketplace upload is claimed. Its publication record `41e27e5c`, a documentation-only batch (D77.14), was fast-forward pushed alone on `ae48f00a` on 2026-11-10 at 22:46:17Z, ending at `41e27e5c718b8df8cdcea2834d1bdcca1e20ec60` (tree `58d7510be56623732beae03131ebee00567ebab7`). Its Python 3.13 Gate 2 on that exact tree passed 27,688 tests with 41 skips (20 workers; pytest 268.78 s, 319.1 s in all), and [natural exact-head CI `42917583571`](https://github.com/MianliWang/pietto/actions/runs/42917583571), push/main attempt 1, completed with success at 23:04:12Z and passed all 21 jobs. |
| Editor core EB2 | `COMPLETED / PUBLISHED` (ED.03 C5 and C4, Z1 and Z2; ED.09 and ED.11; ED.05 under D77.06's conditions): `pietto lsp` completes from the static vocabulary and then the identifiers of the open buffer, except the word being typed, and answers hover and definition for the field reads and relationship calls of a single file's JOIN relations, for the field and `let` reads of `let` values, `select` items and `where` of a project relation without JOIN, and for a `from` that reads a project relation let, each from a binding the analysis keeps, through [standard LSP](editor-lsp.md). Other uses have no fact; ED.03's item (5) is delivered in part (ED.11), because the analysis keeps no exact per-use binding for the other reads, `let` uses, `def` calls and parameters, or relationship parameters, and this version does not project a relationship call's arguments. Its four commits, `9264295a` (C5), `945f9ada` (C4), `3bf3aae3` (Z1) and the [E-C completion audit](editor/ed03-completion-audit.md) `4ef90859` (Z2), end the repairs before the `0.1.11` cut and take that batch's Gate 2 and natural exact-head CI `43347023208` (see that row); they ship in `0.1.11`. By the lead's ledger, outside Git, EB2's own batch audit found three low findings, and the batch audit of the repairs before the cut, which carry EB2, was clean with four low findings. The [completion audit](editor/ed03-completion-audit.md) leaves to EB2's publication record its editor checks, with the VS Code host check of C5 and C4 or NOT_RUN and its reason, the closeout read of the eligible CI health and alerts of the latest published head, and the final E-C ledger figures. The lead's records hold no package smoke and no host check of EB2's head; the package smoke that built the published `0.1.11` wheel and sdist, which carry EB2, passed (see Repository package and CLI). The extension's `0.4.0` runs with Pietto `0.1.11` from PyPI in VS Code 1.145.2 (see VS Code extension) passed a completion step in a project module through `vscode.executeCompletionItemProvider`: `select` as a keyword, `shape` as a keyword and a snippet, `Int`, `coalesce` and the file's own `audit_users`, and not `emails`, which only another open file writes. None of their steps reads the hover and definition facts that C4 adds. That completion step is related evidence, not the host check that the completion audit asks for, which repeats ED.09's word-suggestion check on `e61444f`. The completion audit's [EB2 publication record](editor/ed03-completion-audit.md#eb2-publication-record), written on 2026-11-15, adds the rest. It read the health of the latest published head `22046a4f` (natural CI `43677803825`): INSUFFICIENT_EVIDENCE with a WATCH screen, and no alert names an E-C test owner. On `4ef90859` (tree `427b976f`), `tests/test_cli_lsp.py` has 121 nodes and `tests/test_project_editor_overlays.py` 9, and a run of the two on that tree passed all of them with no skip; the Gate 2 log records totals only, and the health of `43347023208` was not read. That record left the connected layer for C5 and C4 NOT_RUN, as it changed only documentation and ran no VS Code host. The completion audit's [E-C closeout record](editor/ed03-completion-audit.md#e-c-closeout-record), written on 2026-11-16 on `107df991`, adds it. On the VS Code 1.145.2 test host, through extension `e61444f` and `vscode-languageclient` 9.0.1, against Pietto at `851ad83f`, ED.09's word-suggestion check passed its 7 checks (an earlier run failed before it wrote a result, from a cause not established, and is kept), and new host steps for the hover and definition facts passed 59 checks, failed none and skipped 3, each skip owned by a protocol test, over plain, percent-encoded non-ASCII and `untitled:` URIs. No editor file changed from `851ad83f` to `107df991`. The closeout read the health of the latest published head `107df991` (natural CI `43888270979`): INSUFFICIENT_EVIDENCE with a WATCH screen, and no alert or suggested action names an E-C test owner. E-C's ledger stands at C at most 8, F 84, D 2,628 and S 0 of `C140/F420/D7800/S12`, excluding the unapportioned shares of the nineteenth review round and the integration, and not counting the closeout record's own checks and publication. All five closure conditions hold, and E-C is closed. |
| Owner decisions of 2026-11-11 | `COMPLETED / PUBLISHED` (D77.14): the documentation-only batch `e0116e41` records the owner's answer of 2026-11-11 at 09:27:08Z in the [decision record](decisions.md) (D77.18–D77.23, PL.07, PL.08, ED.07, EX.02, D78.06–D78.09, D79.09–D79.12 and D80.08) and the publication of the EB1 record `41e27e5c`. It was fast-forward pushed alone on `41e27e5c` on 2026-11-11 at 15:54:29Z, ending at `e0116e4121e818b30827b876435783b0dd580e75` (tree `2bb2d9877e4fa94ac29d329804d5ae4ffd818f51`). Its Python 3.13 Gate 2 on that exact tree passed 27,688 tests with 41 skips (20 workers; pytest 296.60 s, 363.2 s in all), and [natural exact-head CI `43053007162`](https://github.com/MianliWang/pietto/actions/runs/43053007162), push/main attempt 1, completed with success at 16:10:57Z and passed all 21 jobs. |
| Owner decisions of 2026-11-11 and 2026-11-12 | `COMPLETED / PUBLISHED` (D77.14): the documentation-only batch `864411cb` records the owner's later answers of 2026-11-11 and 2026-11-12 (PL.09, PL.10, D77.24, ED.09–ED.11 and D79.13–D79.15) and the lead's decisions ED.08 and D78.10 in the [decision record](decisions.md), and the E-C midpoint. It was fast-forward pushed alone on `e0116e41` on 2026-11-12 at 08:15:07Z, ending at `864411cb2ab4a89deccd14904de3e35f67b04010` (tree `81195455c702c667eed96ffb80706b259580574f`). Its first Python 3.13 Gate 2 on that exact tree stopped on resource pressure (exit 75) and is kept; the second passed 27,688 tests with 41 skips (8 workers, not D77.17's 20: the batch launcher's default, a lead deviation since corrected; pytest 396.63 s, 443.2 s in all), and [natural exact-head CI `43181411369`](https://github.com/MianliWang/pietto/actions/runs/43181411369), push/main attempt 1, completed with success at 08:34:15Z and passed all 21 jobs. |
| Repairs before the `0.1.11` cut | `COMPLETED / PUBLISHED` (PL.21): 21 commits on `864411cb`, ending at `4ef90859ec9366088af1a74690fc35ee5344de7f` (tree `427b976ff3228a73fdcb0c20fb1d9d4e957c377d`): the decision record `0dd3adfc` (PL.11–PL.24, D77.25–D77.41, ED.12 and EX.03–EX.06), the refusal of MySQL `Float` list membership over two row reads `ad5bf64a`, the two compiled-bundle repairs `b69ba8e2` and `93414084`, the 13 repairs of PL.18 and PL.19 from `4bd05ba7` to `6b0cb0a9`, and Editor core EB2. It was fast-forward pushed on `864411cb` on 2026-11-13 at 01:43:28Z, by the lead's ledger, which the creation of its natural CI at 01:43:31Z corroborates. Its Python 3.13 Gate 2 on that exact tree passed 27,758 tests with 41 skips (8 workers, not D77.17's 20: the batch launcher's default, a lead deviation since corrected; pytest 445.11 s, 504.2 s in all), and [natural exact-head CI `43347023208`](https://github.com/MianliWang/pietto/actions/runs/43347023208), push/main attempt 1, completed with success at 02:02:06Z on 2026-11-13 and passed all 21 jobs. |
| Batch after the `0.1.11` publication | `COMPLETED / PUBLISHED`: three commits on `d03d6e4b`, the publication record of `0.1.11` with the owner's later answers of 2026-11-13 `6bb870c5` (PL.26, D77.42–D77.49), the README slimmed, at the owner's request, to current support and the roadmap `e2b63e3a`, and the Dependabot updates #113 (`actions/setup-java` `v6.2.0`) and #111 (`ruff` `0.17.4`), which the owner asked the lead to handle, as one maintenance commit `a015afcf`. They were fast-forward pushed together on 2026-11-13 at 11:25:38Z, by the lead's ledger, which the creation of its natural CI at 11:25:39Z corroborates, ending at `a015afcf710aaa63b9aeb4b39e31ea0a1cb793b5` (tree `248d74f983d2a3f8b0d913e4fb679d6d17d180a3`). Dependabot closed #113 and #111 unmerged at 11:27:48Z and 11:28:11Z, after the updates reached `main`. Its Python 3.13 Gate 2 on that exact tree passed 27,758 tests with 41 skips (20 workers; pytest 278.76 s, 329.1 s in all), and its package smoke, needed because the README and `uv.lock` are package inputs, passed; by the lead's ledger, outside Git, its batch audit was clean, with two low findings. [Natural exact-head CI `43416974151`](https://github.com/MianliWang/pietto/actions/runs/43416974151), push/main attempt 1, completed with success at 11:43:46Z on 2026-11-13 and passed all 21 jobs. |
| First `0.1.12` batch | `COMPLETED / PUBLISHED`: ten commits on `a015afcf`, the refusal of a `Timestamp` output without a source meaning `10407b3b`, `now()` outputs `a5c8c691`, S05 `f7ce41e9`, S06 `f41e6863`, `now()` in `relay_live` and PostgreSQL R2 `a6332646`, Wave A S25 `ad54f94d`, the three PL.23 repairs `efd6a3ba`, `26021566` and `3458ee3b`, and the decision record `d068b0cb` (D77.50–D77.55). They were fast-forward pushed together on 2026-11-13 at 18:44Z, by the lead's ledger, ending at `d068b0cbb6bf75d6ad316a75cbedce19d5c0b22a` (tree `5b1ef0e18dc21c00b739f2e0213edbe3039f9ba9`). Its Python 3.13 Gate 2 on that exact tree passed 28,107 tests with 41 skips (20 workers; pytest 397.74 s, 484.5 s in all), and its package smoke passed; by the lead's ledger, outside Git, its batch audit was clean, with its low findings fixed in passing (D77.51). [Natural exact-head CI `43485587196`](https://github.com/MianliWang/pietto/actions/runs/43485587196), push/main attempt 1, completed with failure at 19:02:41Z on 2026-11-13: 19 of 21 jobs passed, and the Windows 3.13 and Windows 3.12 jobs each failed 26 tests through two defects of the tests, not of the product; that head and its failed CI are kept. The repair child `0541765a` changes only tests: the S25 tests write their files with LF line ends, since a carriage return unpairs a file by design (D77.36), and the test of a `Timestamp` output without a source meaning checks the `execute()` refusal first and skips its `save()` half where `fcntl` is missing, as the other job-runtime tests do. It was fast-forward pushed alone on `d068b0cb` at 19:35Z, by the lead's ledger, ending at `0541765a85c8eaf29a8b77f1e52dcef2f57a2d0f` (tree `9f96ea99fd1d0ab8434126d7fa89a256828ebec0`); by the same ledger its two reviews were clean, with one low finding fixed in its message. Its Python 3.13 Gate 2 on that exact tree passed 28,107 tests with 41 skips (20 workers; pytest 335.06 s, 408.2 s in all), its package smoke passed, and [natural exact-head CI `43493658185`](https://github.com/MianliWang/pietto/actions/runs/43493658185), push/main attempt 1, completed with success at 19:53:21Z on 2026-11-13 and passed all 21 jobs. |
| Second `0.1.12` batch | `COMPLETED / PUBLISHED`: seven commits on `0541765a`, S12 `b768d63d`, S09 `271c6c14`, S13 `abf10555`, S07 `08024040`, Wave A S16 `6e50893a`, Wave A S10 `13c6ab53` and the decision record `e71f6aab` (D77.56–D77.59). They were fast-forward pushed together under D77.06 on 2026-11-14 at 03:04:19Z, by the lead's ledger, ending at `e71f6aab69a4a5613b955f791626f46c86770f93` (tree `cfd49f707cdd1c9652a0806de6046fa53f6d3ead`). Its Python 3.13 Gate 2 on that exact tree passed 28,875 tests with 41 skips (20 workers; pytest 359.65 s, 429.3 s in all), and its package smoke passed; by the lead's ledger, outside Git, its third batch audit round was clean, with its low findings fixed in passing (D77.51). [Natural exact-head CI `43549679582`](https://github.com/MianliWang/pietto/actions/runs/43549679582), push/main, completed with success at 03:19:54Z on 2026-11-14 and passed all 21 jobs. |
| Third `0.1.12` batch | `COMPLETED / PUBLISHED`: twelve commits on `e71f6aab`, the MySQL rows read after a server error `60076a51` (D77.63), R01's refusal of a MySQL `Float` membership in a let with `capture` lines `812144cb` (D77.62), the refusal of project stages over rows without fields `2d05babe` (D77.64), S01 `65f75708`, S03 `adff0bce`, S15 `2a6159b3`, Wave A S08 `dec3fcc1`, Wave A S11 `739f3ae0`, Wave A S14 `9b7b914f`, Wave A S17 `e3c6d035`, R02 `96430bc3` and the decision record `86dafa98` (D77.60–D77.65). They were fast-forward pushed together under D77.06 on 2026-11-14 at 07:08:07Z, by the lead's ledger, ending at `86dafa9816de3d297a73d1804c51e54fdacdd426` (tree `4f35124567a0de4630b676041c5dd737d300c7ab`). Its Python 3.13 Gate 2 on that exact tree passed 30,004 tests with 42 skips (20 workers; pytest 410.42 s, 465.2 s in all), and its package smoke passed; by the lead's ledger, outside Git, its two review lenses, which stood for the batch audit, found no code defect at medium or above, and their documentation medium and lows were left to the fourth batch (D77.69). [Natural exact-head CI `43569642808`](https://github.com/MianliWang/pietto/actions/runs/43569642808), push/main, completed with success at 07:24:56Z on 2026-11-14 and passed all 21 jobs. |
| Fourth `0.1.12` batch | `COMPLETED / PUBLISHED`: five commits on `86dafa98`, the third batch's review follow-ups `ce8b72d9` (D77.69), R2's refusal of the MySQL forms that `0.1.11` refused `75d658d1` (D77.67, D77.68), S06's `same_value` in a JOIN `on` `10e29939` (D77.52), R08's MySQL `Int /` where its literal proves it `d0ea1db6` (D77.75) and the decision record `e18d3673` (D77.69–D77.75). They were fast-forward pushed together under D77.06 on 2026-11-14 at 11:33:30Z, by the lead's ledger, ending at `e18d3673a4d4151d0bb73eafdfe8c68fe24745f8` (tree `9b7bc006fad6a2f9cff43e0bb91cee01c245a2e9`). Its Python 3.13 Gate 2 on that exact tree passed 30,457 tests with 42 skips (20 workers; pytest 555.61 s, 625.4 s in all), and its package smoke passed; by the lead's ledger, outside Git, its two review lenses were clean, with their low findings fixed once and not reviewed again (D77.70). [Natural exact-head CI `43590596831`](https://github.com/MianliWang/pietto/actions/runs/43590596831), push/main, completed with success at 11:52:47Z on 2026-11-14 and passed all 21 jobs; its `Target mysql` job is the MySQL full receipt of S06's `same_value` in a JOIN `on` (D77.71). |
| Phase78 SQLite B1 | `COMPLETED / PUBLISHED` (D78.01–D78.05): `pietto emit-sql FILE --dialect sqlite` writes SQLite SQL for a flat single-file subset, as text or CLI JSON v1, qualified in process on one measured SQLite build (release `3.53.1` with its source id and compile options); no project mode, execution or result reading. On 2026-11-11 the owner had the validator declare the `qualified` SQLite class (D78.07) and authorized a PostgreSQL 18.6 byte replay (72-5, D78.08); its campaign passed that day for all 105 entries, and its result is judged on every runner (D78.10). S01–S04 are integrated as one commit each, replayed on 2026-11-14 onto `ab594829` after the `0.1.12` publication, with B1's only release-note fragment in S01's commit, above the PK, Phase79 S01–S04 and S07, and Phase80 IB1 (S01–S05 and PK-80) commits of the same candidate chain; Phase79 S06 and S08 sit above them, and Phase80 S06 (IB2), which follows IB1's natural CI, is not in the chain ([B1 record](phases/phase-78/route.md#b1-record)). With Phase79's midpoint record, Phase79 S04's result-reader wiring (D77.83), Phase79 S06 and S08, which complete DuckDB B1, and the Phase77 follow-up package (D77.80), they form the Phase78–80 integration batch: 23 commits on `ab594829`, fast-forward pushed together under PL.31 on 2026-11-14 at 21:54:54Z, ending at `94b4097a5ec3e1fa5936e352d5b63bf84ec4d688` (tree `58f5e2810fe016c63def144a8eec81e1389c6248`); its Python 3.13 Gate 2 on that exact tree passed 30,779 tests with 65 skips (20 workers; pytest 489.42 s, 542.2 s in all), its package smoke passed and the DuckDB extra start passed 92 tests, and its batch audit's one real bug, the owner-answer times of PL.30–PL.32, was fixed before that Gate 2 with no real bug left; its [natural exact-head CI `43645308189`](https://github.com/MianliWang/pietto/actions/runs/43645308189), push/main attempt 1, completed with success at 22:14:04Z and passed all 21 jobs (PL.13, PL.31). B1 rides the `0.2.0` line (PL.04, PL.21), was published in one fast-forward push with all of DuckDB B1, which meets AD78.02 (PL.32), and ships in `0.2.0`, published on 2026-11-15 (PL.37). B2, project mode with its aggregates and the read-only execution of a caller's SQLite file, whose Gate 1 the owner approved on 2026-11-15 (PL.47), closes Phase78 with its first tier (the Phase78 row); the owner authorized B2 to write single-file `Bool` literals as `1` and `0`, since the `TRUE` and `FALSE` that `0.2.0` and `0.2.1` write can resolve to an output alias or a column of that name (PL.54). |
| Phase79 DuckDB B1 | `COMPLETED / PUBLISHED` (D79.01–D79.16, AD79.01, AD78.03): an explicit-module project compiles one limited query over a `duckdb.arrow("key")` source with `--dialect duckdb`, and `execute(route="duckdb_arrow")` runs it in process on DuckDB `2.0.0` over an owned copy of a caller's Arrow table, with the `execute-duckdb` extra ([DuckDB Arrow route](spec/duckdb-arrow-route-v1.md), [DuckDB local path](capabilities.md#duckdb-local-path)). S01–S05 (S05 in the PK commit) and S07 were integrated one commit each, with B1's only release-note fragment in S01's commit, and replayed on 2026-11-14 onto `ab594829` after the `0.1.12` publication, where S04's result-reader wiring followed (D77.83 (c)). S06, the native qualification, is `1abbc7d5`, restacked unchanged from `ff74023e`: its in-process run of 2026-11-14 accepted every unit on its first attempt and carries under D77.50. S08 is the closeout with the [B1 audit](phases/phase-79/completion-audit.md). By the owner's answer, S06 and S08 sit on top of the candidate chain, above SQLite B1, and the whole chain was published in one fast-forward push (PL.32): 23 commits on `ab594829`, pushed under PL.31 on 2026-11-14 at 21:54:54Z and ending at S08 `94b4097a` (tree `58f5e281`). Its Python 3.13 Gate 2 on that tree passed 30,779 tests with 65 skips (20 workers; pytest 489.42 s, 542.2 s in all), with its package smoke and the DuckDB extra start (92 passed); its batch audit's one real bug was fixed before that Gate 2; its [natural exact-head CI `43645308189`](https://github.com/MianliWang/pietto/actions/runs/43645308189), push/main attempt 1, completed with success at 22:14:04Z and passed all 21 jobs. The [B1 audit](phases/phase-79/completion-audit.md) records these facts, the goldens and the ten-slowest profile. B1 does not complete Phase79: `0.2.0`, published on 2026-11-15 (PL.37), carries B1 only (PL.33), and so does `0.2.1`. B2, whose Gate 1 the owner approved on 2026-11-15 (PL.47), is Phase79's second slice on the Phase79 ledger: replayed onto the head that published batch 2, its first tier is implemented and natively qualified in T01–T08 and was published as one batch under PL.52, ending at `107df991`, for `0.2.2` (PL.55, [B2 audit](phases/phase-79/b2-completion-audit.md)). Its midpoint was answered after T06–T08 had run: the first tier is pushed as it stands, and the second goes into the owner's plan (PL.54), where it comes before the Phase82 freeze; Phase79's completion audit waits until it is done (PL.57, PL.58). The second tier (D79.17–D79.30, on its ledger P79T2) opens `Date`, `Timestamp` and `Decimal(p, s)` fields, `Int` and `Float` arithmetic in the final projection, and several sources joined by `inner` and `left` equality JOINs over a tuple of inputs, one source read twice included, and reads every result in batches. Its native qualification, preregistration v7, frozen on 2026-11-18, accepted U0, U1, U2 and U3 each on its first attempt. Its batch of 11 commits on `900e8915`, which carries the closeout and Phase79's [completion audit](phases/phase-79/t2-completion-audit.md) (`d8752465`) and two fixes after it, was published under PL.52 on 2026-11-18 at 02:44:31Z, ending at `df8817d3` (tree `3aeb74f2`), for `0.2.2` (D79.21). Its Python 3.13 Gate 2 on that tree passed 31,384 tests with 162 skips (20 workers; pytest 671.21 s, 768.5 s in all), with the `sqlite_file` route's tests run with the `arrow` extra (80 passed, none skipped), its package smoke, the six interop consumers, the sdist member check and the DuckDB extra start (284 passed), and its natural exact-head CI `44225459194`, push/main attempt 1, passed all 21 jobs and completed with success at 03:07:00Z, so Phase79 is done (D79.23). |
| Parallel work packages | `GATE 1 APPROVED` on 2026-11-10 (PL.01–PL.06): the editor core [E-C](editor/ed03-route.md), [Phase78 SQLite B1](phases/phase-78/route.md), [Phase79 DuckDB B1](phases/phase-79/route.md) and [Phase80 interoperability](phases/phase-80/route.md) run beside Phase77 on their own ledgers. The Phase78–80 integration batch is published (`ab594829..94b4097a`, 2026-11-14, PL.31), and so is the second `0.2.0` push (`94b4097a..51003154`, 2026-11-14, PL.35); Phase78–80 work outside a pushed batch stays a local candidate. Phase78–80 code, tests, goldens, extras, lock changes and release-note fragments stayed off `main` until the `0.1.11` cut (PL.04), while their route and decision records could reach it earlier; since the release commit `d03d6e4b` (PL.26) they publish under their own push authorizations and ride the `0.2.0` line (PL.04, PL.21), but their release-note fragments stayed off `main` until `0.1.12` was published (PL.29), since its assembly took every fragment present; they reached `main` with the integration batch, and the `0.2.0` release commit assembled them (PL.04, PL.21); E-C batches publish under D77.06's conditions (ED.05). E-C's [midpoint](editor/ed03-route.md#midpoint-unfreeze-and-closure) passed on 2026-11-11, and on 2026-11-12 the owner doubled every ledger (PL.09). E-C is closed: the connected layer for C5 and C4 has run, and its closeout record is in the [completion audit](editor/ed03-completion-audit.md#e-c-closeout-record) (see Editor core EB2). |
| Phase77 | `COMPLETED / PUBLISHED` under the [completion audit](phases/phase-77/completion-audit.md) (D77.83): S26, the audit and the `0.1.12` release commit `cfafcef3` were published as one batch, whose Gate 2 sealed tree `97a64315` and whose [natural exact-head CI `43600539878`](https://github.com/MianliWang/pietto/actions/runs/43600539878) passed all 21 jobs (the Repository package and CLI row). The audit's ten-node profile of the health of CI `43590596831` was not observed before that seal (PL.07): the lane that prepared that batch's tree had no network and no health access, so no performance claim rests on the profile. Gate 0 is bound to the published head `ab972f36` with natural CI `42831340276`, and its [Gate 1 record](phases/phase-77/route.md#gate-1-record) is D77.08–D77.13. It integrated the [Phase77 scope](phases/phase-77/route.md), S01–S07, S09, S12, S13, S15, S19, S20, S26 and S27 (D77.26, D77.32, D77.35), under `C560/F1700/D70000/S24` and the fixed, offline database profile (M77.01, D77.01–D77.05, D77.18, PL.09); the qualification frameworks run on the Docker Engine (D77.19); MySQL nested results moved to a separate work package with its own Gate 1 (D77.32), and the Wave A slices S08, S10, S11, S14, S16, S17, S18 and S25, whose campaigns D77.19 put on rootless podman, to a separate Wave A work package that redid them one slice at a time in the narrowest form, S25 and S16 first, and published all eight in the first three `0.1.12` batches, each in its paired forms only (D77.35, D77.36); every other nested and Wave A form keeps `main`'s refusal. Later batches publish under D77.06, and documentation-only or tool-only batches under its conditions (D77.14); the missing S04, S05 and S09 materials and the numeric R4 and B10 baselines are re-authored and re-run (D77.15); while the owner is away, a new owner-level question takes the fail-closed default and enters the D77.07 packet (D77.16); retained exceptions follow D77.07; Gate 2 runs with 20 workers (D77.17). New backends use small Pietto-owned adapters with sqlglot only as a test oracle (AD78.01); SQLite B1 is implemented in parallel with Phase77 and Phase79 and publishes after DuckDB B1 (AD78.02). Core `0.1.11` ships with the repairs ready at its cut, and Phase77's remaining slices continue into `0.1.12` (PL.21); it was published on 2026-11-13 from the release commit `d03d6e4b` (PL.25, PL.26). The owner's later answers of 2026-11-13 (D77.42–D77.49) add a `now()` output slice to `0.1.12` and a separate slice for `now()` in `relay_live` and R2. At about 15:50Z the owner took the lead's recommendations (D77.50–D77.55): a passed native run holds for a rebased or stacked commit when the package is unchanged, the experiment documents are byte-identical and the images and runtime are the same, the low findings of a review that found only lows are fixed in passing, S06's `same_value` in a JOIN `on` follows S06 as its own commit for `0.1.12` and Phase77's closure waits until it lands or is judged not to open, and the pure verifier repair proceeds once its design review is clean. For the second `0.1.12` batch the lead ruled on S12's corrected MySQL expectation and its PostgreSQL half (D77.56), the withdrawal of S09's MySQL `UUID` header parameter (D77.57) and S13's first attempt (D77.58), and read D77.50's comparison as setting aside the harness's install identity and clock fields (D77.59). For the third `0.1.12` batch the lead ruled on Wave A S17's MySQL native length (D77.60), R02's void seventh-freeze run (D77.61), R01's counterexample repair (D77.62), the MySQL rows read after a server error (D77.63), project stages over rows without fields (D77.64), S09's MySQL queries in R2 (D77.65) and the R2 class of every Phase77 MySQL form (D77.66). The owner answered at 06:05Z on 2026-11-14 that R2 refuses the MySQL forms that `0.1.11` refused (D77.67), which the lead ruled R2 tells by rule two (D77.68), and at about 07:00Z and 07:05Z that documentation-only findings do not hold a push and that the fix round of findings that are not real bugs is not reviewed again (D77.69, D77.70). For the fourth `0.1.12` batch the lead ruled where S06's `same_value` in a JOIN `on` lands and how its runs count (D77.71, D77.72), confirmed how R2's refusal was stacked (D77.73), recorded R08's void first stage-2 run (D77.74) and opened R08 on its new freeze's two accepted runs (D77.75). That batch, published at `e18d3673`, holds the third batch's review follow-ups, R2's refusal of the forms `0.1.11` refused, S06's `same_value` in a JOIN `on`, R08's MySQL `Int /` where its literal proves it and this record. S26, the [phase-end acquisition, capability, cadence and package closure](phases/phase-77/route.md#s26-closure-record), and S27, the [completion audit](phases/phase-77/completion-audit.md) with AD77.03, follow on `e18d3673` as local candidate commits that change only documentation and publish with the `0.1.12` release commit. On 2026-11-11 the raw qualification campaigns ran on the Docker Engine (D77.19) against the wheel of `e0116e41`; the first run of each framework was void through a framework defect and is kept. A ready result below only permits the next experiment, a candidate emission of Pietto SQL, and opens no form. The numeric R4 re-run (D77.15) found S01's five families and S02 ready. The B10 re-run found nine S06 shapes ready, while `semi_exists` and `semi_exists_not_ne` stay refused as counterexamples. Its third counterexample, `semi_in`, is a two-column native `IN` that no Pietto form writes; the single-column `Float` relation membership that `main` emits on MySQL stays and gains qualification cells (D77.28). Of the two shapes that needed a B10 disposition, `anti_not_exists` goes on to a narrow candidate experiment (D77.30) and `semi_exists_ne` stays refused (D77.29). S05's plain statistics are ready, but on MySQL eight S04 `Int` statistics (`stddev`, `variance`, `pvariance` and `pstdev` on two inputs) fell outside their bound and S05's `sum` and `avg` read back infinity. S13's ordered `first` and `last` matched on PostgreSQL and, on MySQL, only for the `Int`, `Float`, `Text` and `Decimal` carriers; the `Bool`, `UUID`, `Date` and `Timestamp` column metadata differed. The S15 run of that campaign was void; its re-run qualified with S15's `Int` and `Float` `/` and `%` ready, but MySQL raised error 1690 for `INT64_MIN / 1` on all five paths, so `Int` `/` stays refused (D77.23) outside R08's literal-proved forms (D77.75), while `INT64_MIN % -1` returned 0. These entered the D77.07 packet: the S06 shapes named above, S04, S05's `sum` and `avg`, S15's `Int` `/` and S13's four mismatched carriers; D77.26 to D77.34 record the packet's dispositions. |
| Phase80 | `COMPLETED / PUBLISHED`; the [completion audit](phases/phase-80/completion-audit.md) covers S01–S05, PK-80 and the S06 audit. `pietto.interop` converts one open `ResultBatch` into a pandas or Polars DataFrame, a NumPy array, a SciPy CSR array or a Matplotlib artist on the caller's Axes ([Python interoperability](interop.md)), with its five `interop-*` extras. IB1, the PK commit, S01–S05 and PK-80, is part of the Phase78–80 integration batch (`ab594829..94b4097a`; its commits: PK `0dd333e4`, S01 `3933b756`, S02 `b5e9a0f7`, S03 `7f9c8d01`, S04 `af43f81f`, S05 `e1067b22` and PK-80 `2a18113e`); its Python 3.13 Gate 2 on that exact tree passed 30,779 tests with 65 skips (20 workers; pytest 489.42 s, 542.2 s in all), its package smoke passed and the DuckDB extra start passed 92 tests, and its batch audit's one real bug, the owner-answer times of PL.30–PL.32, was fixed before that Gate 2 with no real bug left; its [natural exact-head CI `43645308189`](https://github.com/MianliWang/pietto/actions/runs/43645308189), push/main attempt 1, completed with success at 22:14:04Z and passed all 21 jobs. IB2, the audit, followed that CI in the second `0.2.0` push with the D80.08 repair (D80.09): five commits on `94b4097a` that end at the release commit `51003154` (tree `8b0a9251`), whose Python 3.13 Gate 2 passed 30,779 tests with 65 skips and whose [natural exact-head CI `43653683641`](https://github.com/MianliWang/pietto/actions/runs/43653683641), push/main attempt 1, completed with success at 23:52:17Z and passed all 21 jobs (the Repository package and CLI row). The surface is alpha until the Phase82 freeze and ships in `0.2.0`, published on 2026-11-15 (D76.14, PL.37); its six release-note fragments reached `main` with IB1, and the `0.2.0` release commit assembled them. |
| Phase78 | `COMPLETED / PUBLISHED` under the [completion audit](phases/phase-78/completion-audit.md). B1 is published and ships in `0.2.0` (the Phase78 SQLite B1 row). B2's first tier (PL.47, on its ledger P78B2) opens SQLite project mode with `having`, `count_distinct`, `avg` of an `Int` and a `sum` of an `Int` whose contract range lies on one side of zero, single files gain the same aggregates except `sum` and write `Bool` literals as `1` or `0` (PL.54), and the read-only `sqlite_file` route runs a project query over a caller's `STRICT` tables on the qualified build ([SQLite project mode](spec/sqlite-project-v1.md)). S06–S12 were published as one batch of 13 commits on `64a7f885`, ending at `31859bc6` (tree `8e8a9fba`), whose Python 3.13 Gate 2 on that tree passed 31,254 tests with 140 skips (20 workers; pytest 488.12 s, 541.2 s in all), with the route's tests run with the `arrow` extra (80 passed, none skipped), its package smoke and the DuckDB extra start (166 passed), and whose natural exact-head CI `43946002245`, push/main attempt 1, succeeded (PL.52, PL.59). R1, the tier's one PostgreSQL replay, passed all 124 entries in its first attempt on 2026-11-17 ([R1 record](phases/phase-78/route.md#b2-qualification-and-replay)). R1, S16, the VR2 fix that lets a split Gate 2's local receipt accept the route's counted ARROW skip and the documentation commit that records the Gate 2 and CI facts of DuckDB B2's batch were published as one batch of four commits on `6a0646b4`, ending at `300f0a93` (tree `9fb0d7c3`), whose Python 3.13 Gate 2 on that tree passed 31,284 tests with 140 skips (20 workers; pytest 518.55 s, 572.2 s in all), with the route's tests run with the `arrow` extra (80 passed, none skipped), its package smoke, the six interop consumers, the sdist member check and the DuckDB extra start (166 passed), and whose natural exact-head CI `44042698462` passed all 21 jobs and completed with success at 08:16:26Z (PL.52, PL.59); `0.2.2` carries the first tier (PL.55). Its second tier (D78.14–D78.17, on its ledger P78T2) is implemented and qualified in two batches: S14's range-proved `Int` arithmetic, S15's windows over one source read and the PostgreSQL replay R2 in the first, and S13a's INNER and LEFT JOINs of sources, S13b's `sqlite_file` route over them, the replay R3 and the closeout in the second; R2 and R3 each passed all 13 entries in their first attempt on 2026-11-18, on the batches' heads before their rebase; a rebased tree keeps them only while its replay binding tests pass ([second tier record](phases/phase-78/route.md#b2-second-tier-record)). Both batches were published after the `0.2.2` release commit and before the Phase82 freeze, so `0.2.2` does not carry them and `0.2.3` does (PL.54, PL.58, PL.64). |
| MySQL catch-up (MC) | `COMPLETED / PUBLISHED` under the [completion audit](mysql-catchup/completion-audit.md); it was published in `0.2.2`'s release batch (PL.85), whose Gate 2, target receipts and natural exact-head CI PL.97 records (the Repository package and CLI row). Gate 0 binds `main` at `107df991` with natural CI `43888270979` ([MC route](mysql-catchup/route.md#gate-0)), and Gate 1 is MC.01–MC.18 in the [decision record](decisions.md#mysql-catch-up-mc-gate-1--owner-answers-and-the-leads-rulings-2026-11-16), the owner's answers of 2026-11-16 (MC.01–MC.12) and the lead's rulings (MC.13–MC.18), revised by PL.67, PL.73, PL.74, PL.86 and PL.91: the MySQL catch-up work package, with no phase number (MC.01), for `0.2.2` before Phase81, on its own ledger `C245/F735/D23,000/S13` with PL.15's automatic raise (MC.07, MC.08). G1, G2 and G3, which widen S02's [`sum(Int)` cell](language.md#aggregates-and-grouping), G4 to G8, which widen it through aliases, imports and an upstream, header parameters, JOINs of sources, conditional sums and chains of levels, the s03n list of S03's neighbours that G7 and G8 hand on, T1's second-level WHERE included (PL.91), and E4, which opens its [narrow cell](language.md#mysql-float-arithmetic-cell) with `*` under MC.05's guard, each matched its own campaign on a new freeze on PostgreSQL 18.6 and MySQL 8.4.12, and two integrity audits let each verdict of the emitted SQL stand (MC.03; the audit's [verdict records](mysql-catchup/completion-audit.md#verdict-records)); G1's campaign ran on its second freeze, after PL.67's repair and PL.73's cast of every grouped `SMALLINT` or `INT` extreme, and E4's raw primitive stage matched before its emitted stage. E4B, the part of C04's E4 that MC.04 left to the owner's plan, with its own Gate 1 and ledger (PL.58 (4), PL.75), joined the same batch: its chains B, C and J opened E4's wider positions on MySQL in [E4B's cells](language.md#mysql-float-wider-cells), each after its own raw and emitted campaigns on PostgreSQL 18.6 and MySQL 8.4.12, and two independent integrity audits let each of their six verdicts stand (PL.78, PL.79; [E4B](mysql-catchup/completion-audit.md#e4b)). D19 prepared a measurement of MySQL R2's first page that did not complete: d19's two campaigns were `MISMATCH` and `UNQUALIFIED_RECEIPT`, each from a harness cause, and d19p did not run; the third freeze ended the measurement, R2's precheck was not extended, and PL.40 D19 returned to the owner after the release, who sent the measurement to MC2, the MySQL catch-up after the freeze, with D19's three repairs and the corrected codes of MySQL's source refusals (PL.40, PL.106; [D19](mysql-catchup/completion-audit.md#d19)). PL.49's 57 surviving mutants were classified with no real defect: the 27 guards that other checks imply are removed and 30 stay, and the repeated MySQL cell derivation skips its compiled passes where no record needs them, with no observable change (PL.49, MC.16 (2)). Every form that MC did not open keeps `main`'s refusal and an approved exception with no target under J12 (3), and the Phase82 freeze ledger rules on it (MC.10). |
| JOIN facts (JF) | `COMPLETED` with its closure record PL.118 (J3), which lands with J2 and PL.113's root fix in one batch. Gate 0 binds `main` at `6a0646b4`, and Gate 1 is PL.61 and PL.62 in the [decision record](decisions.md#join-facts-jf-gate-1--owner-answers-and-the-leads-rulings-2026-11-17), the owner's answers of 2026-11-17 and the lead's rulings: a work package with no phase number that settles the Phase82 freeze ledger's row on JOIN key and grain facts in J0–J3, on its own ledger `C25/F130/D2,300/S3` with PL.15's automatic raise; the ledger stayed open for the next batch, C2b, and closed with its records (PL.118 (6), PL.129). Live semantic analysis is the only authority for those facts (PL.61). J1 recorded the decision and the adapters' fence and shipped in `0.2.2`; J2, which aligns the compiled replay with the same law, PL.113's root fix, which keys a grouped query by its GROUP BY items, and J3, the closure, followed the `0.2.2` release commit, before Phase82's Gate 1, and Phase82 audits the closed decision. The proofs that the owner asked for on 2026-12-02 and the widening of `key_matches` landed in the batch C2b, whose record PL.129 closes the ledger, before the freeze release `0.2.3` (PL.127). J1 was published in the batch ending at `900e8915`, whose natural exact-head CI `44166283520` passed all 21 jobs, and the JOIN cells of SQLite B2's second tier, which was published after `0.2.2`, joined the cells that J2 ran again (PL.72). |
| Phase81 | `COMPLETED` with its [completion audit](phases/phase-81/completion-audit.md) (81-B), after 81-A was published at `588d9093` under PL.52 (natural CI `46151800984` failed in its Windows package smoke and CPython 3.14.10 jobs) and its repair child `3b604f68`'s natural CI `46165658483` passed. Gate 0 binds `main` at `d2298193`, whose natural CI `46096387561` passed, rebound from `900e8915` (natural CI `44166283520` passed) and first bound on `300f0a93` (natural CI `44042698462` passed) ([Phase81 route](phases/phase-81/route.md#gate-0)), and its Gate 1 is PL.50, adopted again on r17's route (PL.58, PL.66): assurance before the Phase82 freeze for selected existing capabilities, CPython 3.14 in full CI, the Windows CLI and compiler claim with execution NOTRUN, the extension's Windows CI, H3's three extensions, the LSP repairs, the release tools in `scripts/`, verification reused inside one public call where measured, and the import time of `pietto.execution` against the target its P01 set, on its own ledger under PL.15, whose use the audit gives. It was implemented beside `0.2.2`, and no Phase81 commit was pushed before `0.2.2`'s release commit and post-release documentation commit; its batches pushed under PL.52 (PL.57, PL.58). |
| Phase82 | `COMPLETED / PUBLISHED` with its [completion audit](phases/phase-82/completion-audit.md), which the freeze batch γ carried to `main` at its freeze commit `91e531ed2a93ed7fe9ea15aa20a3165aaf5d6acd` (tree `d1c75eff`), pushed at 16:00:16Z on 2026-12-04 after the owner said "冻结" (translated: "freeze") for that sealed tree at 16:00:00Z (PL.99 (5), PL.120 (12)); its natural CI `47371061946` passed all 43 jobs, and Phase83's [Gate 0](phases/phase-83/route.md#gate-0) records the freeze's commit and tree. Gate 0 binds `main` at `5233358b`, the batch C2a that brought JF's J2, PL.113's root fix and J3 ([Phase82 route](phases/phase-82/route.md#gate-0)), and its Gate 1 is the owner's answers that its [Gate 1 record](phases/phase-82/route.md#gate-1-record) cites and the lead's decisions of PL.126. From the freeze release `0.2.3` the public contracts of `0.2.x` are frozen: the contract pages that the [compatibility policy](spec/compatibility-policy-v1.md#scope) lists, with the policy and the [support matrix](spec/support-matrix-v1.md), every row of the [freeze ledger](roadmap.md#phase82-freeze-ledger) ruled, and the surfaces that stay alpha under their own clauses. Before γ, the α batch (the header rule's removal, `fmt`'s normalization and P10-L4's repair) and one batch of C2b, the midpoint's PFX defect repairs, β, MT2's repairs (PL.133) and the repairs of CX-02 and CX-04 landed on `main`; the notes of `0.1.2` to `0.2.2` are [archived](release-notes-archive.md). Phase83 published `0.2.3` (PL.124 (3), PL.127, PL.137). |
| Phase83 | `COMPLETED / PUBLISHED` with its [completion audit](phases/phase-83/completion-audit.md), which its closure batch carries. Gate 0 binds `main` at `91e531ed`, the freeze batch γ, which landed on the owner's "冻结" (translated: "freeze") of 2026-12-04 and whose natural CI `47371061946` passed ([Phase83 route](phases/phase-83/route.md#gate-0)), and its Gate 1 is the owner's answers of PL.135 and the lead's decisions of PL.136, with the rows that its [Gate 1 record](phases/phase-83/route.md#gate-1-record) cites: the release audit and publication of the freeze release `0.2.3` under PL.124 (3) as PL.127 reads it, compared with the freeze and with `0.2.2`, on its own ledger `C16/F150/D8,000/S4` under PL.15. Its record and release commit were pushed as one batch at 19:08:00Z on 2026-12-04, whose natural CI `47405077146` passed all 43 jobs, and `0.2.3` was published from the release commit at 19:29:28Z (the Repository package and CLI row; PL.137); its post-release documentation and completion audit are its closure batch, under PL.135 (2). No Gate 2 or natural CI on the release path failed, so PL.135 (3)'s byte reading was not needed; the release window, in which `main` took only Phase83's batches, closed when the assets were read back at 19:29:39Z. |
| Phase90 | `COMPLETED / PUBLISHED` with its [completion audit](phases/phase-90/completion-audit.md), which its closure batch carries. Gate 0 binds `main` at `a3f6f748`, Phase83's closure batch, whose natural CI `47429568599` passed all 43 jobs ([Phase90 route](phases/phase-90/route.md#gate-0)), and its Gate 1 is the owner's answers of PL.138 and the lead's rulings and readings of PL.139, with the rows that its [Gate 1 record](phases/phase-90/route.md#gate-1-record) cites: the Rust stage on `main` (PL.109, PL.115), five landings behind a second build entry, L1 the base, L2 the compile side, L3 the runtime side, L4 the surfaces with the rehearsal of `90-PG` and L5 the switch `90-SW` that releases `0.2.4`, each a batch whose review is the comparison byte for byte over the whole corpus and one focused round, on its own ledger `C45/F700/D16,000/S6` through L4 under PL.15. The pushes of L1–L4 are pre-authorized in PL.56's shape (PL.138 (6)), and L5 needs the owner's approval of `0.2.4`, which PL.153 (1) gives under its conditions; the record is L1's first commit. L1, the base, was pushed at 05:11:46Z on 2026-12-05, ending at `31e0bbdb`, whose natural CI `47482566952` failed only in a Windows test that L1 added; its repair child `3193d33a`'s natural CI `47486947402` passed all 61 jobs in 20.8 minutes, and the child `b0b96c04`, CI topology 5 (PL.140), passed all 52 jobs in natural CI `47496834917` in 18.7 minutes. L2, the compile side, with PL.141–PL.145, was pushed at 07:24:36Z on 2026-12-06, ending at `b8015539`, whose natural CI `47622727457` passed all 43 jobs in 18.0 minutes: in a native install `check`, `emit-sql` for PostgreSQL and MySQL and of single SQLite files, `fmt`, `migrate`, `explain`, `pietto.compiler` for PostgreSQL and MySQL and `pietto lsp` run in Rust, byte for byte with the pure build, while Python's `argparse` reads the command line but for `emit-sql --project` and `pietto.compiler`, whose arguments the native build parses with its port of `argparse`; its repair child `41bab00d` removed PL.140's queue-order gate (PL.146), and its natural CI `47627906225` passed all 43 jobs in 19.6 minutes. L3, the runtime side, with PL.147 and PL.148, was pushed at 22:00:18Z on 2026-12-07, ending at `f5e4e250`, whose natural CI `47929226006` passed all 43 jobs in 50.35 minutes, its Rust checks and its Linux and macOS tests building without a cache, a push that changes `rust/` and that PL.148 (3) lets pass 20 minutes: in a native install the bundle calls, `execute` on every route, the workspace, job, sink and saved-result calls, `pietto.interop`, and project emission and `pietto.compiler` for SQLite and DuckDB also run in Rust, byte for byte with the pure build but for the differences that its register rows record, under 20 route keys. L4, the surfaces, with PL.149 and PL.150, was pushed at 11:16:12Z on 2026-12-08, ending at `f1c098ab`, whose natural CI `48048090530` passed 42 of its 43 jobs, `Native / Rust checks`, building without a cache, cancelled at its 60-minute limit; its repair child `6033c2a0` gives that job 90 minutes, and its natural CI `48063166729` passed all 43 jobs in 46.95 minutes: in a native install the command line is parsed in Rust too, under 21 route keys with `api.cli`; the known differences that the [route's L3 entry](phases/phase-90/route.md#l3-runtime-side) lists are repaired but for over-refusals of deeply nested expressions, which under PL.150 its native release-note fragment lists, and two that the [route's L4 entry](phases/phase-90/route.md#l4-surfaces) keeps known, the `on` of 488 comparisons with a literal, which L5 measures again, and job storage's native refusal on linux-aarch64, which L5 registers (PL.148 (4)); the wheel carries the vocabulary file, and the release recipe's four-platform wheels run each day and on the release commit, which publication requires green. L5, the switch, with PL.151–PL.154, cut on `6033c2a0`, was pushed at 02:48:25Z on 2026-12-10 as 18 commits ending at `f45007a9` (tree `65a190a9`), `90-PG`, whose natural CI `48459443997` passed all 45 jobs of CI topology 7 in 68.38 minutes: the native build is the only implementation, on CPython 3.13 or later, from four `cp313-abi3` wheels and no sdist. `0.2.4`, the first release that carries a native artifact, was published on 2026-12-10 from the release commit that follows it (the package row, PL.155). The lanes that prepare the landings run in the Rust sandbox's Stage 2 (PL.112, PL.119), whose recapture at `0.2.3` differs from the freeze only in version strings and code identity. |
| Package compilation (PC) | `COMPLETED / PUBLISHED` with the [completion audit](package-compilation/completion-audit.md) that it shares with PC2, which their closure batch carries: a work package with no phase number whose nine commits PC0 to PC8 landed as one batch, with one Gate 2 and one natural CI (PC.03), at `c5abc61051063920d951856c2c0c01c1791f8a0f` (tree `45bc8e0d`), pushed on 2026-12-10 at 17:23:56Z after its Gate 2 passed; its natural CI `48603662206` passed all 45 jobs. Its Gate 1 is the owner's answers and the lead's record of 2026-12-05 in the [decision record](decisions.md#package-compilation-pc--owner-answers-and-the-leads-record-2026-12-05), PC.01 to PC.03: `check --project`, `emit-sql --project`, `compile_sql` and `compile_all_sql` compile the package tree of a `schema_version = 4` project as one set of explicit modules, and a module imports every kind from a direct dependency with a `package:NS/NAME/PATH` target ([roadmap](roadmap.md#package-compilation-pc)). It was published in `0.2.5`, with PC2, on 2026-12-11 (PL.152 (1), PL.156 (2), PL.157). |
| Package-root completion (PC2) | `COMPLETED / PUBLISHED` with the [completion audit](package-compilation/completion-audit.md) that it shares with PC, which their closure batch carries: the next phase after Phase90, a work package with no phase number (PL.151 (2)), whose eight commits landed as one batch (PC2.05) at `26b04e0c9313b7849a4053de4c1a716128168e53` (tree `68dbe504`), pushed on 2026-12-11 at 04:12:56Z after its second Gate 2 passed; the first failed in one server set on a fault of the sandbox's server scripts, repaired outside the repository. Its natural CI `48711546142` failed in one test that opened a job workspace on hosted storage, and the head is kept; its repair child `83b3ee07a` reached `main` with the `0.2.5` release commit, whose natural CI `48726256103` passed all 45 jobs (PL.157). Its Gate 1 is the owner's answers and the lead's rulings of 2026-12-08 in the [decision record](decisions.md#package-root-completion-pc2--owner-answers-and-the-leads-rulings-2026-12-08), PC2.01 to PC2.09: on a `schema_version = 4` root, `fmt --project`, the relation columns of `explain --project`, the alpha `pietto lsp`, `collect` and `unnest` in package modules, and `compile_query` with `execute()` on the direct routes open, the root package's pin is optional, and the package explain document is retired ([roadmap](roadmap.md#package-compilation-pc)). It was published in `0.2.5`, with PC, on 2026-12-11 (PL.156 (2), PL.157). |
| Next | Phase90, the Rust stage (PL.109, PL.115), is complete (its row and its [handoff](phases/phase-90/completion-audit.md#handoff)): L1 to L5 landed and `0.2.4` is published (PL.152 (1), PL.155). `0.2.5`, the release after `0.2.4`, is published with the package-compilation work package PC and the next phase, PC2, package-root completion (their rows and their [handoff](package-compilation/completion-audit.md#handoff); [roadmap](roadmap.md#package-compilation-pc), PL.143, PL.151 (2), PL.156 (2), PL.157). Phase84 is open: its Gate 1 has the owner's answers (PL.158; PL.161 (1), (2), (8)), its common part, local fetch by pin, is under way, and its network slice under `--sources` and the export line, to dbt and then Cube, run as sandbox lanes; a dbt to Pietto migration tool, the tentative candidate 105, is planned after the export line, as a phase with its own Gate 1 (PL.161 (2)). `0.2.6`, the release after `0.2.5`, is published with project mode's refusal of a window structural literal beyond the i64 range with PIE-S2104 (PL.158 (2)), the CI speed lane's topology 8 (PL.158 (1), PL.160) and B6's other repairs (PL.161 (8), PL.162). Phases 85 to 89 have their Gate 1 answers (PL.161 (3) to (7)), and their lanes and releases follow PL.161 (8). Phase86, sparse beyond 4,096 and the domain-adapter rulings, is open on its [route](phases/phase-86/route.md) (PL.161 (4)): its batch adds `pietto.interop.to_scipy_coo` for the next `0.2.x`, gives DLPack a ruling and turns the other subjects of row 86 into deferral rows, and its completion audit follows its natural CI. Phase89 keeps exact predicate transfer on paper and measured (PL.161 (7)), on its [route](phases/phase-89/route.md), and stays open (the lead's ruling P89-1). Phases 84 to 89 keep the owners of the [roadmap](roadmap.md#future-roadmap-v6) but where PL.161 (5)'s ownership table moves some of Phase87's other subjects elsewhere, and the subjects that PL.161 (3) to (7) defer stay with their phases as deferral rows: Phases 84, 87, 88 and 89 are built on Rust after full parity (PL.117), and each adds in a `0.2.x` release only what the [compatibility policy](spec/compatibility-policy-v1.md#compatible-changes) allows; every later release is a `0.2.x` until the owner names the switch to `0.3.x` (PL.158 (3)). The first `0.2.x` release after the freeze release is the switch `0.2.4`, on Phase90's figure for L5 and its release (PL.148 (2), PL.153 (7)), so the REL ledger (PL.98 (4), PL.127), which covers the `0.2.x` releases between the freeze release and the switch, covers none; the dependency batch for #134–#137, which the lead prepares, and the language reference's repair R1-R1-2, which the Phase83 [completion audit](phases/phase-83/completion-audit.md#debts-and-untaken-items) gives the first `0.2.x` after `0.2.3`, wait for a `0.2.x` release after `0.2.6`. Before `0.2.3`: the Phase77 [handoff](phases/phase-77/completion-audit.md#next-phase-handoff) names Phase78, SQLite, next on the roadmap: its [B1](phases/phase-78/route.md) ran beside Phase79 DuckDB B1 and Phase80 under PL.01–PL.06 and was published with all of DuckDB B1 in one push (AD78.02, PL.32), and B2, project mode, is scheduled (PL.47). The Phase78–80 integration batch (`94b4097a`) is published with its release-note fragments, which the `0.1.12` publication let reach `main` (PL.29), and with Phase79 S04's result reader wired on the readers that `0.1.12` published (D77.83). Under the owner's release authorization of 2026-11-14 (PL.31), the `0.2.0` release commit followed Phase80's [completion audit](phases/phase-80/completion-audit.md) in the second push and carries DuckDB B1 only (PL.33, PL.36); it was published with IB2, the D80.08 repair, the Phase79 record and the rulings of PL.35 as one batch, and `0.2.0` was published on 2026-11-15 with the tag `v0.2.0`, the GitHub pre-release and the PyPI upload (PL.37). After `0.2.0` the owner chooses the next phase following an external audit (the Phase80 [handoff](phases/phase-80/completion-audit.md#handoff)). The owner answered the open items of the handoff on 2026-11-14 (D77.76–D77.83): a small Phase77 follow-up package makes PostgreSQL R2 refuse a first page that R2 does not read (D77.80) and runs the narrow experiment on MySQL `Float` `same_value` in a JOIN `on` (D77.77), a MySQL catch-up phase after Phase80 takes the other MySQL `sum(Int)` forms and C04's E4 (D77.76, D77.78), the MySQL `UUID` header parameter stays withdrawn (D77.79), and S12's cache and Wave A's byte-for-byte pairing stay (D77.81, D77.82). The handoff's debts keep their owners. After that audit the owner chose `0.2.1`, a pre-release of the leftovers of Phase80 and earlier, before Phase81 and the MySQL catch-up phase (PL.40, PL.41); its batch (PL.43), which also carries the MySQL `Float` `same_value` in a JOIN `on` that D77.77's experiment qualified and ends at the `0.2.1` release commit (PL.45), was published as one batch under PL.42, and `0.2.1` was published on 2026-11-15 with the tag `v0.2.1`, the GitHub pre-release and the PyPI upload (PL.46). Batch 2 (M11–M16), a maintenance batch of tests, CI configuration, scripts and documentation that `v0.2.1` does not carry, completed the third whole-tree test pass and F3 (PL.40, D14; PL.49), and the interop relief is implemented in seven commits that follow it (PL.53); both were fast-forward pushed as one batch under PL.42 and PL.52 on 2026-11-16, ending at `851ad83f`, whose [natural exact-head CI `43814266697`](https://github.com/MianliWang/pietto/actions/runs/43814266697), push/main attempt 1, passed all 21 jobs, with no tag or upload. The owner answered the Gate 1 sheets of SQLite B2, DuckDB B2 and the interop relief on 2026-11-15 (PL.47): after the natural CI of the `0.2.1` post-release documentation commit passes, each holds its own Gate 0, with SQLite B2 integrating after batch 2 and DuckDB B2 replayed onto its head, and each may enter the `0.2.x` release that follows its Gate 2, `0.2.2` at the earliest, which PL.55 makes `0.2.2` for the first tiers of both B2 parts and the relief, with every release approved on its own. At their midpoints the owner sent the second tier of each B2 part to the owner's plan (PL.54), where they come before the Phase82 freeze (PL.58): DuckDB B2's first tier is published, ending at `107df991`, its midpoint answered after T06–T08 had run, and SQLite B2's first tier is complete: S06–S12 are published (`31859bc6`), R1, the tier's one PostgreSQL replay (PL.47), passed on 2026-11-17, and its closeout S16 closes Phase78 with its [completion audit](phases/phase-78/completion-audit.md); R1 and S16 were published as one batch ending at `300f0a93` (PL.59). Phase81 was stopped: on 2026-11-16 the owner stopped it after the lead had started its Gate 0, which was never pushed, and drafted the plan of the later phases, bundling several phases for parallel scheduling, which the lead reviewed (PL.54, PL.57); Phase81 follows that draft's new route, which adopts every answer to the lead's Phase81 Gate 1 sheet (PL.50) again, and its next revision, r17, which the lead drafted and the owner reviewed, was dispatched on 2026-11-17, so Phase81's route binds its Gate 0 and its implementation ran beside `0.2.2` (PL.58, PL.65, PL.66). The MySQL catch-up work package MC is complete under its [completion audit](mysql-catchup/completion-audit.md) and was published in `0.2.2`'s release batch (see its row). `0.2.2` carries all the work before Phase81, the MySQL catch-up included, and the owner authorized its publication once its gates passed (PL.55, PL.56); it also carries DuckDB B2's second tier and JF's J1, and E4B, whose lists had all qualified when its final assembly started, while SQLite B2's second tier publishes after it (PL.61, PL.64, PL.85). After `0.2.2` come psycopg 3.3.9 and NumPy 2.5.5 in one batch (PL.89) and DuckDB 2.0.1 in a batch of its own (PL.92); minor tooling updates land under a standing authorization (PL.93), and no release comes before the freeze release, which is `0.2.3`, with JF's proofs and the widening of `key_matches`, batch C2b, merged before it (PL.127). The `0.2.2` release commit follows the other commits of its release batch, and they were published as one batch under PL.56 and PL.85 (3) (PL.96); `0.2.2` was published on 2026-11-27 with the tag `v0.2.2`, the GitHub pre-release and the PyPI upload (PL.97). Among the existing-defect repairs that it carries under PL.13 (b) are the cast of every grouped MySQL `SMALLINT` or `INT` `min` and `max` with R22's widening, the cast of MySQL's four ranks in project mode, R2 and single files (PL.67, PL.71, PL.73), and the replay's refusal of forged aggregate arguments, a `let` read through included (PL.70), and MySQL's refusal of an unread `Decimal`, `Date`, `Timestamp` or `UUID` header parameter of a query that projects plain fields, which the language reference had documented (PL.95). Releases stay on `0.2.x` through the Phase82 freeze and the Phase83 publication, and Phase90's Rust rewrite releases as `0.3.0` (PL.51), which PL.152 (1) renumbers `0.2.4`. The batches of SQLite B2, of DuckDB B2, its second tier included, and of E4B may be fast-forward pushed under D77.06's conditions without a new request, with no tag, GitHub release or PyPI upload (PL.52, PL.64); SQLite B2's second tier's and Phase81's parts of that authorization apply since the `0.2.2` release commit was pushed, before which none of their commits was pushed, and E4B's slices reached `main` in the release batch, so its part applies to its later batches (PL.57, PL.58, PL.64, PL.85). |

The 2026-11-09 continuation found the earlier `/tmp` candidate snapshots and
raw validation artifacts absent. The recovered Phase77 candidates, raw
evidence and cost ledger are owner-held working records outside Git;
recovered source and historical tool summaries replace neither missing native
receipts nor a Gate 2. The original
PostgreSQL TLS comparison failure stays preserved: its oracle confused the
public error category with the route-specific detail, and a minimal corrected
child passed a new 18-cell campaign against the unchanged public contract.

## Phase67 当前路线

[Phase67 brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/brief.md)与[固定16-Slice route](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slices.md)保留原A01–A18及N67=16。
Phase67 `COMPLETED`，Slices01–16 `COMPLETED / PUBLISHED`；Slice16 `COMPLETED / PUBLISHED`。
正式head `2f280ea02b974c0ab7e6e8e07017b960b55f850a`、tree `82c4ee8ecb4718d5110630d8759eaad2102163e1`、
sole parent `437916ecf59d8873ef154a1e09f1e48e76884edf`，自然CI36373861089/push/main/attempt1。
[实质完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/completion-audit.md)的候选文字由[唯一闭环规则](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-16.md#唯一闭环规则)
指定的S16外部final-state激活；不能由本文或PASS文字自证，也不改写旧合同。
原120groups/118damage、SDK9、22neutral全文、八cell三route/28raw保持为本轮回归义务。
七类installed fixtures、五类captured-native replay与descriptor-only ORDER分层；
`pietto[arrow]` / `pyarrow==25.0.1`可安装而result API仍private，package/CLI0.1.0。

## Phase68 当前路线

[Phase68 brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/brief.md)、[20行route](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slices.md)、[S20合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-20.md)与[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md)承载当前 owner；[S19合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-19.md)与[S03合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-03.md)保留历史。
Phase68 `COMPLETED`；[S01原合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-01.md)；Slice01 COMPLETED / PUBLISHED，依据 head `5d9645e796a3408e60a4a93ba0b263b8a40b1ef4` 与自然 CI36499401981/push/main/attempt1。
Slice02 COMPLETED / PUBLISHED，依据 head `86ed839878b877f9ea363c146b939cacf23c43ff`、tree `bda78b078699b8c1978cd65a2f5b65b32f8e56ff` 与自然 CI36508766895/push/main/attempt1；[S02原合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-02.md)的 PRODUCT_GATE_BLOCKED_REPLAN 保留为历史。
Slice03 COMPLETED / PUBLISHED：head `069a5bab80bf8fda1ca04f5a08446fb0f2940881`、tree `dcec7f5e0829b32ac0153e8581a0550bca5889aa`，自然 CI36532317073/push/main/attempt1；内部 gate QUALIFIED_UNDER_THIS_DISPATCH，P1/P2 与 private PG 最小纵向按各自边界闭合。
Route of twenty positions: S01–S20 COMPLETED / PUBLISHED；全部 A01–A22 与目标 exclusions 保留。S05 original-output/PB、S06 compositional R2、S10 source-free bundle/loader 与 midpoint、S11 durable job store 与独占 publisher、S12 不可变 chunk/committed checkpoint/retention 基础、S13 R1 已保存结果恢复与重新授权、S14 R2 同版本提取恢复与持久 occurrence 覆盖、S15 持久临时流式交付与合作 sink 提交、S16 原子完整代发布与丢失回复后查询、S17 有界多作业执行、背压与并发安全回收、S18 执行 extras、安装后的恢复运行时与精确兼容边界、S19 全矩阵差分保证、联合崩溃历史、同保证并发与阶段末获取合并。
[Validation Consolidation C01](spec/validation-consolidation-c01-v1.md)：C01 COMPLETED / PUBLISHED，head `6d32ece0328d4760645faf2423d38dd2a2ef0c96`，CI36544619465/push/main/attempt1；独立于20个产品位置，原S03 HOLD/失败及闭合记录保持。
Slice04 COMPLETED / PUBLISHED，head `15c64d5ad8d5680abd1d08a5ff4d43e94d0a8aab`，CI36613787353/push/main/attempt1；[S04原合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-04.md)与失败记录保留。
Slice05 COMPLETED / PUBLISHED，见[Slice05](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-05.md)与外部完成记录；head `01e509bf2cb2b83f1e699e089f3b1e5f7b3ea0b1`，CI36641150728/push/main/attempt1。[Slice06](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-06.md) COMPLETED / PUBLISHED，head `196c3108b887dc2b6ab2417d9ad478ae76b8e818`，CI36677611835/push/main/attempt1；原 PG structural-window int32 argument correction 和失败历史保留。[Slice07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-07.md) COMPLETED / PUBLISHED，head `58b93255d66dca7b9b8b3a750be3e3d6abd03492`，CI36820279356/push/main/attempt1。[Slice08](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-08.md) COMPLETED / PUBLISHED，head `e6719209bd935f0f4063959ffa64b47d548dcdfd`，CI36926813328/push/main/attempt1。[Slice09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-09.md) COMPLETED / PUBLISHED，head `bd92c2c9f29d3b47aa94ea7dfcb5a6fe2e564b68`，CI36977540827/push/main/attempt1。[Slice10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-10.md) COMPLETED / PUBLISHED，head `e8fbc5ed60eebb0bf9ad772f08a1b50b48d1c17c`，CI37181864937/push/main/attempt1：可信 compiled build、独立 loader、source-free value binding 与新 live/bundle 双入口接入三条原生路线。新 PG rows/ADBC 共用有限来源资格与 fresh PG managed premise；legacy PG rows/MySQL 保留各自原合同。operator compliance NOT_INDEPENDENTLY_VERIFIED，native lifetime exclusion NOT_DEMONSTRATED。S10 要求 fresh acceptance/qualification，不复活 serialized live authority。[Slice11](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-11.md) COMPLETED / PUBLISHED，head `383747bbf5c4fe3142a01a15cef3fa34543015bf`，CI37188868480/push/main/attempt1：显式合格私有工作区与测量 SQLite/ext4 profile、durable job/generation/binding/attempt 与 operation 身份、per-job 锁加持久 publisher epoch 写端围栏；存储的 outcome 只是历史，不是执行授权。[Slice12](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-12.md) COMPLETED / PUBLISHED，head `d4d5f157df739a92e310ad23ac156ba4f66cb4cc`，CI37229699158/push/main/attempt1：显式 v2 工作区（v1 不升级、不迁移）、由真实受检 S10 owner 捕获的有界不可变 chunk 文件、文件先于元数据持久、S11 围栏下的不可变 checkpoint 与连续 committed frontier `[start, stop)`、retain/release 引用基础；committed 不等于完成。[Slice13](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-13.md) COMPLETED / PUBLISHED，head `a223d2e469fb941f7206b85467b66349d3075678`，CI37275267364/push/main/attempt1：显式 v3 工作区、进程内新鲜已保存结果读取授权、绑定精确 checkpoint 与固定 extent 的 consumer、有界重分批与稳定 `(generation, position)` occurrence 标签、围栏下的显式本地确认链；R1 从不访问源。[Slice14](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-14.md) COMPLETED / PUBLISHED，head `d9646b574509aff9d0dbfab98a29a25ab97ff6bf`，CI37364275901/push/main/attempt2（attempt1 托管运行器分配失败，经用户授权一次完整重跑）：显式 v4 工作区、首次捕获前与 capture 同事务登记的 R2 规格与稳定资格描述、新进程完整重新资格认证与 guard、从位置 0 的有序重新枚举与 occurrence 对账屏障、围栏下补洞与后缀续写及每个 chunk 的真实 producing attempt；R1 仍不访问源。[Slice15](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-15.md) COMPLETED / PUBLISHED，head `ccda584ca93ad92b54154f958c8405a23efc8ae3`，CI37401687496/push/main/attempt1：显式 v5 工作区、独立私有目录与数据库的参考合作 sink（主键即 `(sink, namespace, epoch, workspace, generation, position)` 效果身份，同键等值 DUPLICATE、异值 CONFLICT，显式查询与同身份有界重提）、已采纳不可变 checkpoint 窗口的临时交付、发送前围栏下的本地意图、sink 观察与派生确认前沿；sink COMMIT/回复/本地确认/R1 确认/source EOF/发布彼此分离。[Slice16](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-16.md) COMPLETED / PUBLISHED，head `cd6dbea4d5b9d2f10265be8eea3a64afa0e3f286`，CI37427084705/push/main/attempt1：显式 v6 工作区（v1–v5 不升级、不迁移）、v6 `record_attempt` 与不可变 attempt 终态同事务写入的 closing observation（closed、受检行数、primary/cleanup 失败类别）、从原始事实重算的完整结果真值表（EOF、COMMIT_ACK、COMPLETE、各路线自身 clean cleanup 词汇、无 primary/cleanup 失败、QUALIFIED 与事务上下文、guard STATIC/FULFILLED、精确 `[0, N)` 覆盖、原始捕获或已对账并重新枚举 `[0, N)` 的 S14 continuation 作为 closing 基础）、进程内新鲜发布授权、发布前在写事务之外逐 chunk 有界复核全部成员、一个围栏写事务内插入不可变 publication 并把准备 retention 转为发布自有保护；cancel-before-publish 拒绝、publish-before-cancel 保留发布与保护，丢失回复后按原 operation 与代精确查询，发布永不撤回/删除，S13 读取仍需新鲜授权，S15 临时效果与 sink 状态保持分离。[Slice17](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-17.md) COMPLETED / PUBLISHED，head `12f0f8adfc2a3873ee31b0bab86e565aa8ab96f3`，CI37459792622/push/main/attempt1（COMPLETED_WITH_DISCLOSED_PROCESS_EXCEPTION：验证并发越界 C16 一次性接受，历史保留）：显式 v7 工作区（v1–v6 不升级、不迁移）、每个工作区一个调用方创建并显式关闭的有界协调实例（非阻塞运行时锁加持久 epoch，第二个协调器 RUNTIME_BUSY）、有界 worker 线程各自开句柄与 per-job publisher、内存资源向量全有或全无预留与写锁下对已提交核算加全部未结预留的持久原子准入、恰好一次结算与后继实例对账、文件名出现之前的 chunk claim 与每准入字节额度、FIFO 工作守恒有界超车、受检批次仅在下游/存储额度存在时拉取的固定高水位、独立于数据额度与满队列的控制通道（原生取消立即发出、持有 Publisher 的 worker 记录持久取消、requested/sent/observed/持久状态分开）、显式未发布代退役（只移除隐式最新 checkpoint 根，发布与退役互斥有序）、S15 未决义务对通用释放的守卫、按代共享/独占生命周期租约、持久精确删除决定、目录同步后的移除观察与崩溃切点续删；已发布代不被退役、撤回或回收，sink 数据与保留不被回收，source/transaction/cleanup UNKNOWN 与 S15 临时效果保留。[Slice18](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-18.md) COMPLETED / PUBLISHED，head `35fb67afa3d12088de7571bfe313c296a68a2f0d`，CI37566435211/push/main/attempt1（初始 head `52551f4aa3a95fd2e5e2d430f1bb572291d22b12` 的自然 CI37560515473 因 CI 才运行的已安装消费者读者遗漏失败并保留；C10 以一次普通修复子提交闭合）：基线为 PR #81 维护 head `9d0866871a45ef17a352b2dc0218942356eb4c21`（CI37495792058/push/main/attempt1）；三个路线 extra `execute-postgres`/`execute-mysql`/`execute-postgres-adbc`（各自 `pyarrow==25.0.1` 加该路线精确驱动），`arrow` 承担无驱动的已保存结果安装；lock 只增加 ADBC manager/driver 1.12.0 与 importlib-resources 6.5.2；所选路线的 pinned 驱动在运行时 admission/worker 之前与 owner 连接之前以 `EXECUTION_DEPENDENCY_MISSING`、该路线既有版本码或原样传播的损坏导入拒绝，PG rows 只接受 binary 实现自带的 libpq，组合环境从不回退到别的驱动；同一 wheel 的六个干净解析安装与逐字节安装来源；v1–v7 与 reference sink v1 不变、无迁移，未知信封、已识别 schema、编译代码兼容与新鲜接受四层分开，存档 S16/S17 运行时绑定实际 wheel 字节。[Slice19](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-19.md) COMPLETED / PUBLISHED，head `ec8a03775ab1f52b72bfd72429a744252e94bcf8`，CI37705001971/push/main/attempt1：基线 B19 为 S18 published head；产品代码与打包输入不变（当前 wheel 即 B19 wheel），由独立推导的必需集合核对 PG 1,328 与 MySQL 636 个 route/entry/origin cell（MySQL 5 个原 owner 排除），准入 R2 cell 以放弃的捕获加新进程完整重新枚举与对账作为矩阵观察并在删源后无驱动读出；S18 12-cell 联合历史、S14 重复恢复/漂移/版本替换、丢失 sink 回复（同身份重发、每个 occurrence 恰好一个效果）、存储层真实 SIGKILL 联合历史（固定前缀 R1、发布切点、两种 cancel/publish 顺序、五个回收切点、读者/回收两种顺序、协调器对账）、各 adapter 原控制族、每路线同保证 serial/concurrent 对比、S16/B19 存档角色兼容，以及与 CI 同形的本地已安装消费者入口；阶段末获取合并共享夹具生命周期、参考 bundle 与 R2 执行，独立断言与新鲜身份保留。campaign04 原生取得、check02 独立验收、full01、exact-head 自然 CI 全部消费者与 owned cleanup 均已闭合。Dependabot #82/#83 维护 head `b4cb9845fa59cec6a3303e2dd21a3ce070f21d72`（CI37711770935/push/main/attempt1）只把 typing-extensions 4.16.0 与 importlib-resources 7.1.0 一致地写入测试前提、PINS、lock 与 S18 读者，产品代码与 wheel 不变，是 S20 基线 B20。[Slice20](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-20.md) COMPLETED / PUBLISHED，head `015c00fcc7af1dbaeb645bbd4de8e9728ab4d1ee`，CI37726349196/push/main/attempt1：仅审计，不实现新能力；[唯一闭环规则](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-20.md#唯一闭环规则)由 S20 外部 final-state 闭合，[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md)与[Phase69 交接](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/phase69-handoff.md)生效，Phase68 `COMPLETED`（恰好二十个产品位置）；更新后传递依赖对下的真实 PG ADBC 查询 NOT_OBSERVED。
Phase66/Interlude V/R1 保持 COMPLETED；post-Phase68 CI/validation performance interlude COMPLETED，见[插段记录](spec/post-phase68-performance-interlude-v1.md)；Phase69 的 [21 片路线](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-69/slices.md) 已闭合 S01–S21。S20 的 `0.1.2` / `v0.1.2` 已发行到 GitHub pre-release 与 PyPI，两渠道确切字节、元数据、安装与公开链接已验证；source head `69192849bb2a4ace73c3f806031616a4c89b555b`，自然 CI38336450052/push/main/attempt1 的 19 个 jobs 与 36 份 required consumers 全部通过。S21 仅作[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-69/completion-audit.md)、复盘与[交接](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-69/phase70-handoff.md)；其普通提交 `177c2e18906f22c3d42a9b0c9d65944d9af5a21d` 的自然 CI38342155897/push/main/attempt1 接受全部 required consumers，Phase69 `COMPLETED / PUBLISHED`。历史 `0.1.0` 与 `0.1.1` 字节不替换；延期 owner 与最晚点已有明确归属，不实现它们，不分配预算。Phase69 之后插入的一期（常用表达式、函数、项目模式 SQL emission 骨干与公开 Timestamp/UUID 含义）连同同批维护 `COMPLETED / PUBLISHED`：首个发布头 `8dcc610c246ed5938e6b6b3789582bddec0bc385` 的自然 CI38479490275 失败并保留，修复子提交 `de887b6219b0359b1b4ba0d225dbf66b3d01688b` 的自然 CI38489278446/push/main/attempt1 接受全部 required consumers；依赖升级批 head `8cc6d5cbdc89a90293f802397184403012703c91`（自然 CI38501677796/push/main/attempt1）是 Phase70 的规划基线。Phase70 的 [brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/brief.md) 与[路线](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/slices.md)已发布（见[决定记录](decisions.md)）。S01–S19 的 24 个实际 Slice 已发布；S19 源 head `6ac82d682ea70056ffbecd64a9f53f72491a51c6` 的自然 exact-head CI `38809622132` 通过 19/19 jobs 与 36 份 artifacts，`0.1.3` 的 GitHub/PyPI 字节、安装和源码归档已核验。S20 审计的普通提交 `51cac2ab32adf26040dff57aff66f524f1a1fb0d` 的自然 exact-head CI38844191993/push/main/attempt1 接受全部 required consumers，Phase70 以 25 个实际 Slice `COMPLETED / PUBLISHED`（见[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/completion-audit.md)）。Phase71 的 [brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/brief.md) 与 [24 片路线](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-71/slices.md) 已由只含文档的路线发布提交 `6e9d7be6` 发布（见[决定记录](decisions.md)），其自然 exact-head CI40250919248/push/main/attempt1 接受全部 required consumers：路线锁定，Phase71 开始。此后 runner acceptance bootstrap（D71.12）的首个发布头 `57c9b2d3` 的自然 CI40284372640 失败并保留，修复子提交 `ad7baf65` 的自然 CI40288345888/push/main/attempt1 的 19 个 job 全部成功；下一版各项合成的候选 `9511f135`（post-Phase70 整合）随后进入 main，其自然 CI40379937842/push/main/attempt1 的 19 个 job 全部成功，包版本字样仍是 `0.1.5`，这不是发行。B1（S01–S03）的批次头 `8e0a77d8` 已 FF 推送，其自然 CI40770576938/push/main/attempt1 的 19 个 job 全部成功，B1 `COMPLETED / PUBLISHED`。B1 之后的 post-Phase70 修正批次（`7d72af64` 与测试工具修复 `1de5d87a`）已 FF 推送，其批次头 `1de5d87a` 的自然 CI40902926684/push/main/attempt1 的 19 个 job 全部成功，该批次 `COMPLETED / PUBLISHED`；其后的依赖维护 `ddd6609e` 的自然 CI40919296103/push/main/attempt1 的 19 个 job 全部成功。其后的 MySQL 单文件对齐 `06d18554` 与 ADBC 1.13.0 依赖维护 `5031a7fb` 的自然 CI40970684057/push/main/attempt1 与 CI40974976408/push/main/attempt1 的 19 个 job 全部成功，两者 `COMPLETED / PUBLISHED`。所有者 2026-10-30 决定：项目模式修正发布后立即发行 `0.1.6`，它包含以上 `0.1.5` 之后的各项与项目模式修正，Phase71 只含已发布的 B1（S01–S03）；Phase71 的完成版改为 `0.1.7`。`0.1.6` 已从发行提交 `bdb3f567`（tag `v0.1.6`）发布到 GitHub pre-release 与 PyPI。Phase71 的 S04–S24 以及期间的 interlude、修复和依赖维护均已在 main 上发布；S24 审计普通提交 `59b26027` 的自然 CI41543143863/push/main/attempt1 的 19 个 job 全部成功，Phase71 `COMPLETED / PUBLISHED`。所有者 2026-11-03 决定把 main `59b26027` 原样作为 `0.1.7` 发行，只改版本与文档；`0.1.7` 已从发行提交 `4c8348a4`（tag `v0.1.7`）发布到 GitHub pre-release 与 PyPI，其自然 CI41627328851/push/main/attempt1 的 19 个 job 全部成功。

## CI remaining-tail maintenance R1

[CI remaining-tail rebalance](spec/ci-remaining-tail-rebalance-v1.md) 是单独计费的维护，
`COMPLETED / PUBLISHED` 仅在 sealed tree 的普通提交、FF push、natural exact-head attempt1
全部13个 jobs、两版本完整 coverage 与8份 raw coverage artifacts、2份 native receipts 验证成功后成立；
此前是 candidate。每版本 `matrix/loadfile`、`standalone/load`、`remaining/loadfile`，
保留完整 U 与六个 mode 节点的全部内部断言。性能结论以实际 hosted evidence 为准，不承诺目标时长。
Interlude V 仍 COMPLETED、total=3；此维护不属于 S4。Phase66 COMPLETED / N66=16，
Phase67 NEXT / NOT STARTED，accepted v4 retained；package/CLI0.1.0。本次结果后停止。

## Interlude V current route

Validation/Test Performance Optimization Interlude V is `COMPLETED`; total route = 3。
S1/S2/S3 `COMPLETED / PUBLISHED` 以 S3 的封存、普通发布、全部新 required jobs、逐版本
coverage reconciliation 和 fresh native raw receipt verification 成功为条件；此前仍为
`ACTIVE / CANDIDATE`。不新增第四个 Slice，不以性能目标未达为由重跑或制造空提交。

- [S1 OOM guard](spec/validation-performance-interlude-v-slice1-wsl-oom-emergency-guard-v1.md)
  保留原 worker ceiling、loadfile、pressure policy 和 owned cleanup。
- [S2 runtime coordination](spec/validation-performance-interlude-v-slice2-runtime-cost-reduction-v1.md)
  的 `MEASURED_GAIN` 是带 environment/cache discontinuity 限定的已发布结论；两次环境重建偏差保留。
  S2 包含测量和实施，不另设 profiling Slice。
- [S3 CI decomposition and closure](spec/validation-performance-interlude-v-slice3-ci-decomposition-and-closure-v1.md)
  每个 Python runtime 两个分区，合计11个 jobs；lock/Ruff共享，typing/generated/golden/installed
  分版本保留；新报告核对独立全量 U、实际 selection 和全部 terminal outcomes；依赖更新仅配置
  明确的 minor/patch groups。hosted timing 与限制见 exact-head CI/closure evidence。

Phase66 remains `COMPLETED`, N66=16；Phase67 NEXT / NOT STARTED，accepted v4 retained。
Phase67 rebind/repository freeze/planning publication 的 execution requires its own dispatch，
本次不启动 Phase67 或 Slice1。package/CLI=0.1.0。

[Slice16 completion audit](spec/phase66-completion-audit-phase67-handoff-v1.md) 已由
`25c595f8673845b2a20f6ea800171452a4498ef4`、natural exact-head 五-job CI `36047376458`
及 fresh raw receipts strict verification 完成 ordinary sealed publication。
Phase66 COMPLETED、Slices1–16 COMPLETED / PUBLISHED；E01–E10 在明确批准的支持域内为10/10，
Phase66 self-owned-open = 0。G8 已关闭，原两次 Slice16 HOLD 均保留历史；N66=16，package/CLI=0.1.0。
Phase67 NEXT / NOT STARTED；Macro-planning decisions ACCEPTED；v4 16-Slice plan 是
pre-activation candidate，尚未 repository freeze/activation，不创建 N67。
未来获得单独授权后，先 rebind v4 plan、应用 audit deltas、发布 planning/lesson records，
再展开 Slice1。[Phase66 retrospective and engineering lessons](spec/phase66-completion-audit-phase67-handoff-v1.md#phase66-retrospective-and-engineering-lessons)
须供后续任务消费。当前 Interlude V 三-Slice 调度见 current route；以下逐 Slice 段落保留当时历史。


Phase 59 and the Validation/Test Performance Optimization Interlude are
completed by live Git and successful natural exact-head CI. Phase 60 and all 13
Slices are completed by live Git and successful natural exact-head CI on its
single Slice 13 publication commit. Phase 61, all 12 numbered Slices, and both
unnumbered Slice 5 prerequisites are completed by live Git and successful
natural exact-head CI on its single Slice 12 publication commit, without a
status-only follow-up commit; `Phase61 self-owned-open = 0`.

Phase 62 and all 16 numbered Slices are completed by live Git and successful
natural exact-head CI on commit
`d9a423fe6822ed549e3063299a4781cd7ed4b480`, run `33598904937`, without a
status-only follow-up commit. Its reconstruction closes
`Phase62 material exits = 15/15` and `Phase62 self-owned-open = 0`.

Phase 63 is active. Slice 1 is `COMPLETED / PUBLISHED` by live Git and
successful natural exact-head CI. It freezes Product/Phase Initiation Gate v3,
the live Pietto and external product/research source audit, Future Roadmap v6,
the complete old-owner migration ledger, Joined Query Block Semantic
Completion, and exactly 16 Phase-63 Slices. It changes no
production/public/SQL/CLI/JSON/package/dependency/workflow/version behavior.

The [repository architecture authority extraction
prerequisite](spec/phase63-repository-architecture-authority-extraction-prerequisite-v1.md)
is an unnumbered, documentation-only authority projection. It is not a
numbered Slice, not Slice 2, and not implementation of Slice 2; it therefore
has no fake lifecycle-table row. Its publication state remains subordinate to
live Git and natural exact-head CI and requires no status-only follow-up
commit.

Phase 63 Slice 2 is `COMPLETED / PUBLISHED`. Its [private query-block
foundation](spec/phase63-slice2-query-block-owner-bridge-row-source-sum-states-mode-boundary-v1.md)
retains the existing declaration/query-block identities, admits only existing
concrete relation outputs or exact VERIFIED Phase-62 concrete JOIN-region final
outputs, preserves `AUTHORED_JOIN_DEFERRED`, and publishes closed concrete or
typed non-concrete construction results. Positive construction is
`EXPLICIT_MODULES`-only; `LEGACY_FLAT` and `PACKAGE_ROOT` remain typed
fail-closed. Slice 2 adds no scalar lookup, bindings, LET, filtering, grouping,
window/QUALIFY, Project IR unary tail, SQL, Arrow, executor, or public behavior.

Phase 63 Slice 3 is `COMPLETED / PUBLISHED`. Its [private scalar-reference
foundation](spec/phase63-slice3-scalar-reference-environment-resolution-facts-type-kernel-adapter-v1.md)
retains exact ordinary/joined field occurrences in structural order, including
duplicate spellings and effective JOIN nullability. Caller-supplied complete
candidate tuples use the existing `ABSENT`/`CONCRETE`/`AMBIGUOUS` status law;
Slice 3 performs no name lookup or winner selection. Pre-resolved exact leaf
occurrences feed the existing `infer_row_expression` kernel, and non-concrete
reference or kernel evidence publishes no partial root type. Slice 3 adds no
bindings, visibility, LET, filtering, grouping, window/QUALIFY stage, Project
IR unary tail, SQL, Arrow, executor, or public behavior. Phase 63 Slice 4 is
`COMPLETED / PUBLISHED`.

Its [private joined scalar binding
foundation](spec/phase63-slice4-bindings-visible-joined-fields-qualified-unqualified-lookup-v1.md)
reuses exact Phase-62 binding occurrences and JOIN introduction provenance.
Visible authored-binding fields and hidden multi-hop fields partition the final
Slice-3 environment without copying or synthetic bindings. Qualified lookup
uses only authored binding names; unqualified lookup retains complete ordered
candidate buckets with no winner. Existing Slice-3 resolution facts and the
semantic type kernel remain unchanged. Slice 4 adds no LET, shadowing,
projection aliases, stage namespace mutation, filtering, grouping,
window/QUALIFY, SQL, Arrow, executor, or public behavior. Phase 63 Slice 5 is
`COMPLETED / PUBLISHED`.

Its [private joined LET namespace
foundation](spec/phase63-slice5-let-stage-namespace-lattice-shadowing-alias-laws-v1.md)
retains exact `LetBinding` occurrences and immutable `POST_JOIN_INPUT`,
source-ordered `LET_BINDING(i)`, and `POST_LET` namespaces over the unchanged
Slice-4 root. Complete-clause admission preserves duplicate, visible-field,
binding/relation shadowing, dependency, aggregate-context, and projection
collision laws. Bare earlier LET values and exact Slice-4 fields feed the
existing type kernel; qualified LET and projection-alias lookup remain absent.
Non-concrete results publish no `POST_LET`. Slice 5 adds no post-JOIN property
bridge, filtering, grouping, aggregate-over-JOIN behavior, window/QUALIFY,
final projection, SQL, Arrow, executor, or public behavior. Phase 63 Slice 6 is
`COMPLETED / PUBLISHED`.

Its [private post-JOIN row-semantic
bridge](spec/phase63-slice6-post-join-row-semantics-nullability-lineage-property-bridge-v1.md)
retains every final joined occurrence, effective nullability and nulling
provenance, exact upstream canonical field identity and existing concrete
module lineage, plus the final Phase-62 relational and multi-fact property
objects. Hidden and repeated occurrences remain complete and distinct.
Computed/LET/grouped/window upstreams with deferred module lineage fail closed;
no legacy name-based lineage is substituted. Non-concrete Slice-5 roots also
publish no concrete row-semantic stage. Historical `AUTHORED_JOIN_DEFERRED`
remains unchanged. Slice 6 adds no filtering, grouping, aggregate repair,
scheduling/effective-output ledger, window/QUALIFY, final projection, SQL,
Arrow, executor, or public behavior. Phase 63 Slice 7 is
`COMPLETED / PUBLISHED`.

Its [private completion
foundation](spec/phase63-slice7-completion-scheduling-effective-output-ledger-module-propagation-v1.md)
retains every exact Project-plan relation owner, exact resolution/JOIN-binding
dependency occurrences, a deterministic dependency-first schedule, and one
canonical-order effective-output entry per owner. Existing concrete outputs and
properties remain object-identical. Concrete Slice-6 readiness is
`JOINED_TAIL_PENDING` with no prematurely published final output; exact
no-JOIN `UPSTREAM_DEFERRED` chains remain recoverable pending across module and
re-export boundaries. JOIN over pending effective authority stays unsupported,
and no relationship/path authority is rebuilt or promoted. Slice 7 adds no
filtering, grouping, aggregate, window/QUALIFY, final projection/output, SQL,
Arrow, executor, or public behavior. Phase 63 Slice 8 is
`COMPLETED / PUBLISHED`.

Its [private joined row filtering
stage](spec/phase63-slice8-joined-row-filtering-v1.md) consumes only exact
canonical-ledger `JOINED_TAIL_PENDING` entries and evaluates authored WHERE
through the exact Slice-6 `POST_LET` namespace. Exact Slice-4 field resolutions,
admitted bare LET values, the existing scalar type kernel, existing aggregate
invalid-context behavior, and the existing Bool predicate consumer remain the
only semantic authorities. Known nullable Bool is legal; known non-Bool retains
`PIE-S2202`; unknown roots receive no Bool cascade. Declarative SQL truth keeps
TRUE rows and drops FALSE/UNKNOWN rows without runtime evaluation.

Concrete filtering retains the exact Slice-6 field tuple and an input-only
preservation witness over the exact Phase-62 property bridge. It neither
strengthens nullability nor derives keys, FDs, value classes, grain, ordering,
cardinality, JOIN refinements, or paths. An absent WHERE remains concrete with
no manufactured predicate or operator. No Project IR output or effective-output
entry is created, and Slice-7 ledger entries remain `JOINED_TAIL_PENDING`.
Slice 8 adds no grouping, aggregate-over-JOIN behavior, window/QUALIFY, final
projection/output, SQL, Arrow, executor, or public behavior. Phase 63 Slice 9
is `COMPLETED / PUBLISHED`.

Its [private joined aggregation
stage](spec/phase63-slice9-joined-grouping-aggregate-global-satisfying-risk-linkage-v1.md)
consumes exact Slice-8 results and publishes closed `ABSENT`, `GROUPED`, or
`GLOBAL` evidence. Group keys retain exact joined occurrences and direct LET
chains; aggregate occurrences reuse current function, argument, result-type,
and diagnostic authority while retaining every underlying field dependency.
Stage outputs remain plan-independent and mint no final identity.

GROUP protection uses only proven STRICT keys/FDs. Aggregate contextual grain,
fanout exposure, pair comparisons, common-grain candidates, and chasm evidence
reuse exact Phase-62 roots. `FANOUT_RISK`, `CROSS_FACT_MULTIPLICATION`, or
`REAGGREGATION_REQUIRED` retains `AGGREGATE_ALGEBRA_REQUIRED` and produces a
typed terminal; no automatic aggregate repair occurs. Risk-free grouped
satisfying sees only exact supported stage outputs and preserves existing
diagnostics plus declarative SQL TRUE/FALSE/UNKNOWN retention.

No final relation output or Project IR ref is allocated, and Slice-7 ledger
entries remain `JOINED_TAIL_PENDING`. Slice 9 adds no window computation,
QUALIFY, final projection/order/limit, ledger completion, SQL, Arrow, executor,
or public behavior. Phase 63 Slice 10 is `COMPLETED / PUBLISHED`.

Its [private joined window-computation
stage](spec/phase63-slice10-generic-window-computation-sites-named-window-reuse-v1.md)
separates generic computation sites from the unchanged selected-output
`WindowOccurrenceIdentity`. The existing selected API now delegates semantic
work to one occurrence-neutral kernel and reconstructs the same result/family,
partition/order, frame, modifier, diagnostic, and named-window facts.
Navigation and frame-value compatibility wrappers use that same kernel.

The exact Slice-2 `QueryBlockOccurrence` feeds the existing Phase-60 named
window declaration DAG and monotonic composer; no second graph or query-block
identity exists. The new pre-window namespace retains exact visible joined
field, field-backed LET, group-key, aggregate-result, and group-key-backed LET
occurrences with complete ambiguity buckets and no joined `RowSchema`, relation
name fallback, hidden-field visibility, or first-name winner. GLOBAL plus a
window remains fail-closed.

All selected computations share one immutable pre-window namespace. Exact
selected result bindings alone enter post-window readiness; earlier window and
ordinary projection aliases do not flow backward. A low-level hidden-inline
builder creates no selected occurrence, alias, binding, or persisted result and
rejects named hidden uses. Any selected or named-window failure publishes no
partial post-window stage.

Window evaluation retains BAG multiplicity, intrinsic grain, and the exact
input property authority by reference; it filters no rows and does not establish
relation ordering. No Project IR output, final field identity, QUALIFY,
projection/order/limit, ledger completion, SQL, Arrow, executor, or public
behavior is added. Slice-7 entries remain `JOINED_TAIL_PENDING`. Natural
exact-head CI owns Slice 10 completion without a status-only follow-up commit.
Phase 63 Slice 11 is `NEXT / NOT IMPLEMENTED`; Slices 12–16 and every Phase-64+
implementation remain unstarted and unauthorized here.

Phase 63 Slice 11 is `COMPLETED / PUBLISHED`. Its [private joined QUALIFY
stage](spec/phase63-slice11-qualify-grammar-ast-semantics-property-transfer-v1.md)
adds one distinct `QualifyClause` after selected/named-window and optional
satisfying semantics but before final ordering and limit. A dedicated QUALIFY
expression grammar adds hidden inline `WindowExpr` values without widening the
global expression grammar; selected and hidden windows share one AST
construction helper. Hidden named uses and window expressions in WHERE, LET,
GROUP BY, and other global scalar contexts remain parser-negative.

Outer bare lookup concatenates exact pre-window inputs and exact selected
window-result bindings, preserving complete `ABSENT`/`CONCRETE`/`AMBIGUOUS`
buckets with no winner. Dotted lookup remains pre-window-only. Ordinary
projection aliases never flow backward. Each hidden occurrence is atomic and
uses the exact Slice-10 hidden builder and pre-window namespace, so it creates no
selected identity/output and cannot consume a selected result.

Exact resolved references and hidden results seed the existing
`infer_row_expression` kernel; the existing Bool consumer accepts nullable Bool
and retains `PIE-S2202` for known non-Bool. `PIE-S2331` requires at least one
selected or hidden window, and `PIE-S2332` preserves unknown versus ambiguous
reference evidence. Existing `PIE-S2308` rejects newly computed aggregates.
SQL TRUE retains a row while FALSE and UNKNOWN drop it.

The preservation witness retains Slice-10 BAG, intrinsic grain, selected result,
and unknown-order authority by reference. It derives no nullability, key, FD,
value class, grain, or ordering fact. No Project IR output, final field,
projection/order/limit, effective-output completion, SQL, Arrow, executor, or
public schema is added; Slice-7 remains `JOINED_TAIL_PENDING`. Natural exact-head
CI owns Slice 11 completion without a status-only follow-up commit. Phase 63
Slice 12 is `NEXT / NOT IMPLEMENTED`; Slices 13–16 and every Phase-64+
implementation remain unstarted and unauthorized here.

Phase 63 Slice 12 is `COMPLETED / PUBLISHED`. Its [private final-output
completion overlay](spec/phase63-slice12-projection-order-limit-final-output-ledger-completion-v1.md)
retains the exact immutable Slice-7 completion, Slice-11 QUALIFY set, canonical
owner order, dependency tuple, and existing dependency-first schedule. Safe
historical outputs and nonrecoverable terminals remain object-identical;
`JOINED_TAIL_PENDING` and recoverable no-JOIN propagation publish either one
all-or-none semantic completed output or one typed causal terminal.

Every completed field retains its exact historical `ProjectModuleSelectFact`,
selected ordinal/item/name, existing `ProjectModuleRowFieldIdentity` with
`RELATION_OUTPUT`, completed `ProjectRowField`, role, and exact Slice-9,
Slice-10, joined scalar, or no-JOIN replay source evidence. Stable output names
retain `PIE-S2304`/`PIE-S2305`; projection aliases do not flow backward. No
historical joined attribution is forged.

ABSENT completion preserves exact row-domain authority; GROUPED retains only
its exact semantic group-key basis without `ProjectGroupedGrainFactorIdentity`;
GLOBAL remains explicit. Relation ORDER is distinct from window ordering,
preserves source order and effective ASC/DESC, enforces current ABSENT/GROUPED
scope and selected-window fallback laws, and keeps GLOBAL plus ORDER
non-concrete. Static LIMIT retains the exact `0..9223372036854775807` law and
`PIE-S2307`, and establishes only a row-count upper bound.

Historical no-JOIN definitions with authored QUALIFY are replayed instead of
blindly reused. Joined and no-JOIN QUALIFY share one predicate kernel while
keeping separate exact lookup evidence; downstream A -> B -> C propagation
uses the original Slice-7 schedule. Slice 12 allocates no Project IR or
`ProjectIROutputRelationalProperties`, changes no SQL/public/CLI/JSON behavior,
and does not construct the Slice-13 completed-result wrapper. Natural
exact-head CI owns Slice 12 completion without a status-only follow-up commit.
Phase 63 Slice 13 is `NEXT / NOT IMPLEMENTED`; Slices 14–16 and every Phase-64+
implementation remain unstarted and unauthorized here.

Phase 63 Slice 13 is `COMPLETED / PUBLISHED`. Its [private completed Project
semantic result](spec/phase63-slice13-completed-project-semantic-result-public-check-boundaries-v1.md)
retains the original `ProjectSemanticResult`, exact VERIFIED Phase-62 root,
`ProjectCompletion`, Slice-12 effective-output overlay, and final diagnostic
projection by object identity. It is successful only when every overlay entry
is concrete and no final diagnostic is ERROR; it does not change the historical
`ProjectSemanticResult.ok` posture.

Final diagnostics preserve the original tuple first, then exact entry-local
ERROR objects in canonical owner order with identity-only deduplication. A
non-concrete entry without its own ERROR receives one authored-span
`PIE-S2333` naming only the relation. Dependency-propagated terminals receive
their own fallback without exposing private terminal reasons, carrier names,
object IDs, internal paths, or Project IR coordinates.

`pietto check --project` consumes completed semantics only in
`EXPLICIT_MODULES`; text success bytes and Project JSON v2 schema/keys remain
unchanged. `LEGACY_FLAT`, `PACKAGE_ROOT`, single-file check, Project Explain,
public API, SQL, Arrow, executor, optimizer, package, dependency, workflow, and
version behavior remain unchanged. Existing Phase-61/62 Project IR is a private
verification prerequisite only and no Slice-14 unary-tail IR is constructed.

Natural exact-head CI owns Slice 13 completion without a status-only follow-up
commit. Phase 63 Slice 14 is `NEXT / NOT IMPLEMENTED`; Slices 15–16 and every
Phase-64+ implementation remain unstarted and unauthorized here.

Phase 63 Slice 14 is `COMPLETED / PUBLISHED`. Its [private query-block Project
IR overlay](spec/phase63-slice14-query-block-project-ir-composition-verification-invalidation-v1.md)
retains the exact Phase-61 Project plan and Phase-62 binary JOIN snapshot, starts
at the exact Phase-62 ending allocation, and continues the same plan-node,
output, input-slot, use, and snapshot-scope domains. Every Slice-12 effective
owner maps to exact historical reuse, historical no-JOIN rebound, a freshly
completed joined/replay unary tail, or one typed zero-allocation IR terminal.

The historical eight-value `ProjectIRLogicalOperatorKind` remains unchanged;
QUALIFY is one private additive operator extension after WINDOW_EVALUATION and
before FINAL_PROJECTION. Joined tails add no RELATION_INPUT, while no-JOIN
replay/rebound consumes the exact active upstream output through existing
resolution/dependency authority. A stale Phase-62 external JOIN input fails
closed as `EFFECTIVE_JOIN_INPUT_REBIND_UNSUPPORTED`; no JOIN is rewritten or
reconstructed.

Occurrence-complete query-block row shapes retain duplicate names, exact field
evidence, effective nullability, and JOIN introduction/nulling provenance.
FINAL_PROJECTION reuses exact Slice-12 field identities. Existing value-class,
key, FD, FD-index, STRICT-closure, grain-factor, and dependency kernels transfer
BAG, properties, grouped/global grain, relation ORDER, LIMIT bounds, effects,
and window policy without a second property engine. Hidden QUALIFY windows
produce no scalar output or final field.

An independent verifier checks exact roots, dense allocation, ledger and active
mapping, reuse/rebind/JOIN laws, operator/evidence order, structural endpoints,
row shapes, properties, grain origins, and graft resistance without invoking
the constructor. Only VERIFIED snapshots derive fresh combined reverse-use,
topological-order, and reachability analyses through one generic actual-use
topology kernel. Invalidation reuses `ProjectIRChangeDomain`; verification is
always `RERUN_REQUIRED`, and a changed Slice-13 root rebuilds the complete
overlay. No persistent cache exists.

Slice 14 adds no public API, CLI, JSON, Project Explain, inspection, pure
boundary, canonical serialization, SQL, Arrow, executor, optimizer, parser/AST,
package, dependency, workflow, or version behavior. Natural exact-head CI owns
completion without a status-only follow-up commit.

Phase 63 Slice 15 is `COMPLETED / PUBLISHED`. Its [private query-block IR
inspection and assurance
boundary](spec/phase63-slice15-inspection-pure-boundary-real-e2e-differential-metamorphic-assurance-v1.md)
admits only an exact VERIFIED Slice-14 analysis bundle. It retains the exact
Slice-14 snapshot, Slice-13 completed result, Slice-12 effective-output
completion, Phase-62 verification/JOIN root, and Phase-61 Project plan without
rerunning any producer or verifier. Runtime sections preserve canonical order,
object identity, explicit `entry.active_output` and `entry.active_properties`,
exact final field identities, terminal blockers, and all combined analyses.
Typed queries return complete winner-free tuples and reject cross-snapshot
refs.

The additive `pietto.phase63-query-block-ir-inspection.v1` pure boundary is
standard-library-only. Its total evaluator validates closed fields/ref domains,
dense combined topology, owner and explicit active mappings, terminal laws,
operators including `qualify`, row/property/key/FD/grain/window structure, and
reverse-use/topological/reachability products before one canonical encoder may
emit bytes. It serializes no opaque snapshot scope or environment/object
identity. Existing `pietto.project-ir-inspection.v1` and
`pietto.phase62-inspection.v1` behavior and canonical bytes remain unchanged.

A self-contained real-authored probe covers reuse, rebound, INNER/LEFT and
accumulated JOIN, WHERE, GROUPED/GLOBAL, satisfying, selected/hidden windows,
QUALIFY, relation ORDER, LIMIT, mixed tails, duplicate intermediate names, and
typed terminals. Process-batched Python 3.12/3.13 hash-seed, relocated-source,
and isolated-wheel comparisons preserve complete records and bytes; required
active-root, window, QUALIFY, ORDER, LIMIT, grain, downstream, reuse/rebound,
terminal, and null-extension metamorphics are fixed by a reviewed manifest.

Slice 15 adds no semantic authority, public API, CLI, JSON, Project Explain,
SQL, parser/AST, JOIN/window/QUALIFY/ORDER/LIMIT rule, Arrow, executor,
optimizer, package, dependency, workflow, or version behavior. Natural
exact-head CI owns completion without a status-only follow-up commit. Phase 63
Slice 16 is `NEXT / NOT IMPLEMENTED`; Slice 16 implementation and every
Phase-64+ implementation remain unstarted and unauthorized here.

Phase 63 and all 16 numbered Slices are `COMPLETED / PUBLISHED`. The [Phase-63
completion audit and Phase-64
handoff](spec/phase63-completion-audit-phase64-handoff-v1.md) reconstructs the
exact 19-commit first-parent chain from the Phase-62 terminal through Slice 15:
15 final numbered Slice terminals, two unnumbered architecture publications,
one preserved failed Slice-1 implementation head, and one successful
non-terminal Slice-9 semantic implementation publication.

The Slice-1 failed head `e5b790b0b1c516bbeb2aac0833d209afe1b83811`
remains immutable with natural CI `33690102213` failure. Its ordinary M1 repair
child `e90e8eb5c3fcee12fb932773959e9b862968776e` has successful natural CI
`33693963322` and is the sole numbered Slice-1 terminal. Slice 9 separately
retains successful semantic implementation `adb1c7ef...` followed by successful
M2 evidence reconciliation `fb0e4584...`; this is not a failed-head repair.

The audit binds all 15 product contracts, principals, source authorities,
terminal trees and successful exact-head CI runs. `Phase63 material exits =
15/15` and `Phase63 self-owned-open = 0`. Historical lifecycle/repair prose and
typed runtime non-concrete states are not open work. Exact generic flat
relational algebra subjects transfer to Phase 64; aggregate algebra and other
Future Roadmap v6 subjects retain their existing later owners.

Package/CLI version remains `0.1.0`; Project JSON v2, text success bytes,
single-file and legacy modes, Project Explain, SQL, package/dependency/workflow,
and private Phase-61/62 observation formats remain compatible. The Phase-63
inspection format is additive and private. Slice 16 has zero production,
grammar/generated, public API, CLI/JSON behavior, SQL, Arrow, executor,
optimizer, package, workflow, version, or Phase-64 implementation delta.

Natural exact-head CI owns Phase-63 completion without a status-only follow-up
commit.

The Validation/Test Performance Optimization Interlude II was `ACTIVE` after
Phase-63 completion and before Phase 64. Its [Slice 1 post-Phase-63 baseline
profiling, cost attribution, and route
lock](spec/validation-performance-interlude-ii-slice1-post-phase63-baseline-profiling-cost-attribution-route-lock-v1.md)
is `COMPLETED / PUBLISHED` by live Git and successful natural exact-head CI. It
profiles only. It changes no production source, validator script, workflow,
xdist policy, Pyright configuration, fixture scope, test selection, assertion,
diagnostic, witness matrix, generated artifact, golden fixture, package,
dependency, lockfile, or version, and retains no profiler in the tree.

Slice 1 rebinds baseline `0cebaf14031779f4a824f1c44e5f7d65a0f5e782` with tree
`1f4d6af00befbac20ec0f639176fc0f9023aedc8` and natural CI `33916022012`. On this
host it measures 11487 collected tests in 2.85s, a 293.94s serial session, a
148.821s validator whose resource-aware `-n 7 --dist=loadfile` tests stage is
97.143s, and CI stage timings on both Python jobs. Cross-process differential
probes are the dominant owner at 190.89s of the serial session and 169.376s of
child wall across 109 processes; Phase-63 Slice 15 is fifth of six probe
families at 11.0% of child wall, not the dominant subprocess owner. Every
measured Phase-61/62/63 semantic, IR, verification, and analysis builder totals
at most 2.65s, and repository-fact acquisition remains approximately one read
and one parse per Python file.

The frozen Interlude II route therefore has exactly four Slices: baseline
profiling and route lock; differential probe and process acquisition
optimization; heavy-file xdist scheduling and isolation decision; and completion
benchmark with Phase-64 readiness assurance. Immutable semantic/IR snapshot
fixture reuse and verification/derived-analysis traversal optimization are
deleted as unsupported by measurement; validator static analysis and repository
reader acquisition remain closed by the first Interlude and are not reopened.
Later Slices may not weaken collected tests, assertions, diagnostics, witness
matrices, Python 3.12/3.13 CI, generated/golden/package gates, semantic
identities, foreign-root or fresh-scope assurance, or the tested serial
fallback, and may not introduce a persistent PASS or result cache.

Interlude II Slice 2 is `COMPLETED / PUBLISHED`. Its [differential probe and
process acquisition
optimization](spec/validation-performance-interlude-ii-slice2-differential-probe-process-acquisition-optimization-v1.md)
is `OPTIMIZED`. It rebinds baseline `69cf857310491b29822302f17d494293e33ff65b`
with natural CI `33954322616` and adds two test-only acquisition owners plus one
principal. Every logical differential request, `observation` invocation,
separate `pietto.cli.main` call, deliberate independent construction, and exact
byte is retained; only physical acquisition falls.

The 62 logical outer requests group into exactly 16 exact process cells keyed by
executable version, `PYTHONHASHSEED`, and import/source root, so nothing is
batched across Python 3.12 versus 3.13, different seeds, checkout versus
relocated source, or source versus installed wheel. A hash-seed cell is never
simulated by mutating the environment after interpreter startup. Standalone,
forward-batched, and reverse-batched acquisition produce identical bytes for all
six families in checkout, relocated-source, and installed-wheel cells.

Physical outer probe processes fall from 62 to 16, nested CLI child processes
from 78 to 9 explicit worker sessions, `uv build` and `uv pip install` from 6
each to 1 each, and parent-observed direct children from 109 to 38. On the frozen
eleven-file profile the cumulative direct-child wall falls from a 171.460s
baseline median to an 85.015s candidate median, a 50.42% reduction against the
required 25% target, with targeted wall falling 46.22% and 194 tests passing on
both sides. Serial, `-n 2 --dist=loadfile`, and `-n 7 --dist=loadfile` runs agree
exactly, acquiring each of the 16 cells exactly once with no leftover lock,
partial result, or orphan process.

The acquisition store is ephemeral: it lives under the current pytest run's
temporary root, is never reused by another run, leaves no repository artifact,
and holds no semantic authority. Slice 2 changes no production, validator,
workflow, xdist scheduling, or Pyright path, weakens no assertion, witness
matrix, or expected manifest, and introduces no persistent PASS or result cache.

Interlude II Slice 3 is `COMPLETED / PUBLISHED`. Its [heavy-file xdist
scheduling and isolation
decision](spec/validation-performance-interlude-ii-slice3-heavy-file-xdist-scheduling-isolation-decision-v1.md)
closes `NO_GAIN — CURRENT LOADFILE AUTHORITY RETAINED`. It rebinds baseline
`3e4646de879becc6a93c1502fb033c716d1bf19e` with natural CI `33961794923` and
retains the preserved failed Slice-2 head `d847132a...` with its successful M1
repair child unchanged.

Every standard pytest-xdist 3.8.0 distribution mode was inventoried. `loadfile`,
`loadscope`, `load` and `worksteal` were screened; `loadgroup` was excluded
because distinct behavior would require a new `xdist_group` marker taxonomy,
`each` because it sends every test to every environment, and `no` because it
disables distribution. No scheduler was installed, upgraded, or written, and no
custom scheduler, duration database, group taxonomy or sharding scheme exists.

At the live resolved worker count of six the `loadfile` baseline median is
100.14s wall over five runs. `loadscope` is 1.79% slower and `worksteal` gains
only 4.24%, against a required 15% and an adoption target of 85.12s. The gain is
smaller than either policy's own run-to-run range, and `worksteal` also shows the
highest peak RSS. Direct tail measurement explains why: the binding constraint is
no longer a heavy file but a single indivisible test whose module-fixture setup
costs 40.92s, which no file-, scope- or test-level scheduler can split. A
four-worker portability run confirms the same conclusion at the public runner
shape.

Every screened mode preserved exact parity: 11,506 collected node IDs with an
unchanged set digest, all passing, 16 acquisition cells produced by exactly 16
batch executions, one `uv build` and one `uv pip install`, correct
checkout/relocated/installed import origins with no checkout fallback, and zero
leftover acquisition locks, failure markers or pending residue. Two consecutive
invocations sharing one explicit basetemp each re-produced every cell, so no
cross-run reuse or persistent cache exists.

Slice 3 therefore changes no production, validator, workflow, batch-child,
probe, differential-family, expected-manifest or worker-count path, and retains
no experimental scheduling code. It makes one authorized isolation repair to the
shared-resource lock ordering in the parent acquisition owner: the completion
marker is now published before the lock is released and both critical sections
re-check their markers, so a waiting worker can no longer produce a shared
resource twice. That defect was exposed by the preserved failed head
`4cfed753...` on the Python 3.12 runner and is independent of scheduler
performance; the repair preserves every request matrix, renderer, expected
manifest and semantic assertion. Interlude II Slice 4 is `COMPLETED / PUBLISHED` and completes the Interlude. Its
[completion benchmark and Phase-64 readiness
assurance](spec/validation-performance-interlude-ii-slice4-completion-benchmark-phase64-readiness-assurance-v1.md)
measures, audits and closes; it implements no optimization and adds no
production or performance mechanism.

The final same-method serial benchmark is a `MATERIAL_IMPROVEMENT`: the serial
session falls from the Slice-1 baseline of 293.94s to a 223.57s median, 23.94%
lower, while the suite grew from 11,487 to 11,516 tests. Collection is
`NO_MATERIAL_CHANGE`, and both Pyright stages remain within noise of their
baselines. The resource-aware and validator comparisons are labelled
`POLICY-LEVEL / WORKER-COUNT-DIFFERENT` because the live resource policy now
resolves five to six workers where the Slice-1 baseline resolved seven; a
fixed-seven confirmation was not run because current resource authority is
lower. Serial maximum RSS rises 22.03%, a `MATERIAL_REGRESSION_EXPLAINED` by
Slice-2's batch acquisition topology, which cut direct child processes from 109
to 38.

Slice 4 also corrects one published Slice-3 evidence row. The acquisition
invariant table recorded 9 checkout, 5 relocated and 3 installed cells, an
impossible partition of 16; the live plan partitions by mode as 8 + 5 + 3 = 16
and independently by version as 9 + 7 = 16, and the Python-3.13 count had been
written into the checkout row. Only that row changed, and the Slice-3 principal
now derives both partitions from the live plan. No Slice-3 timing, candidate
result, `NO_GAIN` disposition, process-cell identity, request count, origin
check or isolation repair changed.

`Interlude II self-owned-open = 0`. Slice 1 profiling and route lock, Slice 2
differential acquisition, Slice 3 xdist scheduling, the Slice-3 isolation race,
the Slice-3 evidence typo, the Slice-4 benchmark and Slice-4 Phase-64 readiness
are all closed. Every Interlude publication head, including the two preserved
failed heads `d847132a...` and `4cfed753...` with their ordinary repair
children, is retained exactly.

Phase 64 **Flat Relational Algebra** is `COMPLETED` only upon successful natural
exact-head CI on its Slice 11 audit commit. Its Slice 1 is
`COMPLETED / PUBLISHED` by live Git and successful natural exact-head CI. Slice
1 freezes a fresh Product/Phase Initiation Gate v3, 13 reconciled live source
findings, three exclusive ledgers, an atomic pull-forward classification for
every owner 65–97, 11 new external reference records, 10 rewriting-premise laws
with 10 independently reproduced counterexamples, the confirmed decision set
D01–D08, and a route of exactly 11 numbered Slices. The controlling evidence is
the [Phase 64 product, source audit, architecture and route
lock](spec/phase64-flat-relational-algebra-product-phase-initiation-gate-v3-source-audit-architecture-route-lock-v1.md).

The frozen authored surface extends the existing `joinBody` with an `ON`
alternative beside the existing `VIA` steps and grows the authored kind set to
`INNER`, `LEFT`, `CROSS`, `RIGHT`, `FULL`, `SEMI` and `ANTI`. New kinds are
direct-binary only; multi-hop `VIA` paths remain `INNER`/`LEFT`, and an existing
named relation is the sole explicit composition boundary, so no inline
path-group or outer-capture syntax is added. Set operations are a top-level
clause over positionally aligned named operands whose `ALL` or `DISTINCT` must
be written explicitly. Row equivalence treats `NULL` as equivalent to `NULL`
and admits `Decimal` only at identical precision and scale, while `Any`,
`Bytes` and `Json` stay fail-closed. Single-match keeps its complete obligation
private and emits a `WARNING` in every check mode for a statically legal but
unproved requirement, so check success keeps one meaning across modes.

Slice 1 changes no production behavior. At that historical boundary the grammar admitted only
`(INNER | LEFT) JOIN` and contains no `UNION`, `INTERSECT`, `EXCEPT`,
`DISTINCT`, `CROSS`, `RIGHT`, `FULL`, `SEMI` or `ANTI`; both fail-closed
effective-JOIN terminals are retained. All 22 inherited assets remain
available, all 12 mandatory Phase-64 initiation questions are answered, and all
15 transferred subjects are assigned to the numbered route. That publication left
Slice 2 `NEXT / NOT IMPLEMENTED`; its syntax implementation is recorded below.

The [unnumbered compilation-boundary repair](spec/pre-phase64-slice2-compilation-boundary-correctness-repair-v1.md)
rejects unsupported QUALIFY at the shared legacy-IR boundary and retains relation
cycles as typed completion failures with precise diagnostics. Natural exact-head
CI on its ordinary publication commit establishes `COMPLETED / PUBLISHED`
without a status-only follow-up. These are public error/admission corrections;
JSON shapes and D01–D08, the 11-Slice route and E01–E12 remain unchanged.
That repair left Phase 64 Slice 2 `NEXT / NOT IMPLEMENTED` and did not start it.


Phase 64 Slice 2 is `COMPLETED / PUBLISHED` by natural exact-head CI. Its
[grammar/AST/spans contract](spec/phase64-slice2-generic-on-join-kinds-set-operation-grammar-ast-spans-v1.md)
retains located JOIN-local ON, additional authored JOIN kinds and alternate set
relation bodies, including omitted quantifiers and repeated operand occurrences.
New forms remain explicitly unavailable through PIE-S2334/PIE-I1000, without
positive ON/set semantics or SQL. The QUALIFY and exact cycle/partial-schedule
repairs remain intact. D01–D08, N=11 and E01–E12 are unchanged.
Phase 64 Slice 3 is `COMPLETED / PUBLISHED` by natural exact-head CI on its
ordinary publication commit, without a status-only follow-up. Its
[condition authority contract](spec/phase64-slice3-generic-on-condition-semantics-authority-separation-v1.md)
retains exact authored uses, pre-match inputs, ordered reference/conjunct facts,
Bool typing and sound null-rejection evidence. Generic ON performs no
relationship discovery; one-VIA refinement retains the base condition and its
applicable upper-bound proof while dropping coverage. Completed semantic roots
retain these facts and exact additive diagnostics. Complete new JOIN operations
remain unavailable through the existing check/IR/SQL boundary. F01/F02, old
JOIN/window/QUALIFY behavior and set-body terminals remain intact.
That publication left Slice 4 NEXT / NOT IMPLEMENTED.

Phase 64 Slice 4 is `COMPLETED / PUBLISHED` by natural exact-head CI on its
ordinary publication commit, without a status-only follow-up. Its
[effective-output JOIN contract](spec/phase64-slice4-effective-output-join-first-generic-vertical-closure-v1.md)
completes supported explicit-module generic INNER/LEFT and one-VIA refinement
through exact scheduled inputs, the existing tail and canonical SELECT output.
Completed joined/GROUPED/GLOBAL/window/QUALIFY/ORDER/LIMIT results can supply
inputs; ordinary downstream replay and subsequent generic JOIN consume their
exact current entries. Original authored uses remain distinct from operative
condition facts and input occurrences. Current property transfer retains actual
proof premises, nested self-use factors and aggregate-safety failures.
Only exact owned temporary diagnostics of successful JOIN operations retire.
F01/F02, later kinds/sets and the other entrypoint boundaries remain.
Combined query-block IR/verification/inspection is explicitly unavailable for
current JOIN roots pending Slice 10; E05/E10 are not fully closed.

Phase 64 Slice 5 is `COMPLETED / PUBLISHED` by natural exact-head CI on its
ordinary publication commit, without a status-only follow-up. Its
[CROSS/RIGHT/FULL contract](spec/phase64-slice5-cross-right-full-output-shapes-null-extension-property-transfer-v1.md)
extends the same direct-binary current region over exact named/effective inputs.
CROSS retains no matching condition or relationship proof. RIGHT null-extends
the whole accumulated left input; FULL null-extends both sides, preserving all
earlier nulling provenance and left-then-right field occurrences. Property and
grain transfer use exact directional premises and preserve nested input uses.
A FULL join of two GLOBAL inputs retains explicit UNKNOWN grain instead of a
false GLOBAL claim; aggregate consumers fail closed through a typed terminal.
Existing SELECT tails, downstream replay/JOIN and all three EXPLICIT_MODULES
check modes complete. At that publication, SEMI/ANTI and set operations remained
unavailable.
Combined current IR/verification/inspection remains Slice 10 work, so E05/E10
are not fully closed.

Phase 64 Slice 6 is `COMPLETED / PUBLISHED` only upon successful natural exact-head
CI on its ordinary publication commit, without a status-only follow-up. Its
[SEMI/ANTI contract](spec/phase64-slice6-semi-anti-left-occurrence-retention-existence-semantics-v1.md)
delivers E03 semantic/check behavior for direct M1–M4 matching. SEMI retains each
accumulated-left occurrence once when any right occurrence matches TRUE; ANTI
retains it once when none do. FALSE/UNKNOWN do not match. Right multiplicity
cannot multiply output, and equal left payloads remain distinct occurrences.
The new output retains exact ordered left fields, hidden path fields and prior
nulling; right fields are predicate-local, with binding/use/dependency evidence
preserved. Later conditions and SELECT tails cannot resurrect consumed fields.
Left keys/FD/grain use subset images; UNKNOWN right grain does not contaminate
known left output, while UNKNOWN left and earlier fanout remain unresolved.
Completed inputs, tail stages, replay/JOIN and import/re-export compose through
all three EXPLICIT_MODULES check modes. JSON v2 and F01/F02 remain unchanged.
Combined IR/inspection and E05/E10 closure remain later work.
That publication handed single-match requirements to Slice 7.
Per-left 0-or-1 output retention does not establish actual right-match cardinality.


Phase 64 Slice 7 is `COMPLETED / PUBLISHED` only upon natural exact-head CI on
its ordinary publication commit, without a status-only follow-up. The
[single-match contract](spec/phase64-slice7-single-match-direction-unit-scoped-proof-obligation-warning-diagnostics-v1.md)
closes E06 semantic/check through explicit private requests over real completed
roots; ordinary compilation has no implicit request and no authored marker.
PROVED retains exact sufficient proof with no warning. LEGAL_UNPROVED retains
downstream enforcement and PIE-S2337 WARNING in LOOSE/CHECKED/STRICT; INVALID
emits separate PIE-S2338 ERROR and no valid obligation. Completed successful
outputs expose the same Diagnostic object through existing text/JSON severity
and success rules, without a JSON v2 shape change.
Counting is actual right BAG matches per exact left occurrence at a direct,
hop-local or complete-path boundary. Directional/refinement AT_MOST_ONE and
exact completed-right LIMIT/GLOBAL producer evidence apply only in their own
scope. Post-JOIN LIMIT/WHERE, SEMI/ANTI output retention, equal payloads and
intrinsic grain are not proofs. Foreign/stale/role/hop/refinement grafts cannot
retain PROVED. Nonempty requests remain rejected by old combined IR/inspection.
Phase 64 Slice 8 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary publication commit. Its
[row-equivalence/DISTINCT contract](spec/phase64-slice8-row-equivalence-distinct-quotient-grain-origin-v1.md)
closes E07 within the amended support domain and the Slice-8 part of E09.
`select distinct:` retains the exact authored span and canonical visible fields;
hidden fields do not enter row equivalence. NULL-equal full-row uniqueness is
separate from keys and total cardinality. DISTINCT_QUOTIENT grain retains input
provenance without a source winner; UNKNOWN inputs may gain a quotient factor,
and sound GLOBAL/input-LIMIT posture remains stronger. ORDER requires visible
values or exact strict FD proof; its own LIMIT applies after DISTINCT.
Unsupported visible types/Decimal evidence emit PIE-S2339; hidden representative
ORDER emits PIE-S2340. D07-FLOAT-DEFERRED excludes participating Float and aliases,
with no finite-value exception; Float row-equivalence: DEFERRED -> Phase 72.
Other Float operations and unaffected historical observer bytes remain unchanged.
Named completed outputs support downstream replay/JOIN and import/reexport.
Phase 64 Slice 9 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary publication commit. The
[set-operation contract](spec/phase64-slice9-set-operations-explicit-all-distinct-output-identity-v1.md)
delivers E08 in its exact supported domain and the set portion of E09. All six
explicit ALL/DISTINCT forms preserve authored left-fold order and repeated uses.
S9-NAME-1 supplies labels from the first authored operand; positional result
identities belong to the set owner, with complete field/type/provenance maps.
Exact width/type and independently validated Decimal parameters are required;
UNION ALL needs no row equivalence, while the other five forms retain the
Slice-8 domain and D07-FLOAT-DEFERRED. Alternative/quotient/subset grain origins
retain safe operation-specific properties without a representative or false
GLOBAL proof. Dependencies precede scheduling; mixed SCCs and their blocked
descendants allocate no output while independent branches remain available.
Completed sets compose through named replay, both JOIN roles, DISTINCT, nested
sets and imports/reexports. Single-match obligations and JSON v2 remain unchanged.
Phase 64 Slice 10 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary publication commit. Its
[combined IR contract](spec/phase64-slice10-project-ir-composition-verification-invalidation-inspection-pure-boundary-v1.md)
closes E10 and the remaining supported-input E05 IR boundary. Dependency-first
composition binds explicit active producers, preserves ordered repeated uses,
remaps JOIN/nulling/grain coordinates and retains complete typed terminals.
Independent verification checks original semantic evidence, fields, properties
and direct/hop/path obligations; invalidation requires rebuild and fresh
verification for changed semantic roots. VERIFIED-only private inspection
retains all matching, DISTINCT/set, ORDER/Decimal and obligation evidence in
`pietto.phase64-flat-relational-ir-inspection.v1`; unchanged historical inputs
keep their old formats and bytes. The pure decoder checks closed document-local
links, including explicit external producers and actual internal JOIN prefixes.
LEGAL_UNPROVED remains an enforcement obligation with PIE-S2337 WARNING;
VERIFIED and pure OK do not establish runtime fulfillment or SQL capability.
E12 provides concrete retained inputs for the later planning owner without
freezing ProjectSQLPlan. That publication left Phase 64 ACTIVE and Slice 11 NEXT.

Phase 64 Slice 11 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary audit commit. The
[completion audit and Phase-65 handoff](spec/phase64-completion-audit-phase65-handoff-v1.md)
binds 13 first-parent publications to ten numbered terminals, the original
successful Slice-1 publication, the unnumbered F01/F02 repair and Dependabot
PR #73 maintenance. The original successful head remains successful; Ruff's
lockfile update is maintenance, not a numbered product Slice.
All E01–E12 have concrete producer/consumer and existing-test evidence within
D01–D08, D07-FLOAT-DEFERRED and S9-NAME-1: `Phase64 material exits = 12/12` and
`Phase64 self-owned-open = 0`. This audit changes no production behavior.
Check success, runtime IR VERIFIED, pure-document OK, backend lowerability and
runtime fulfillment remain distinct; unproved single-match obligations persist.
That audit left Phase 65 `NEXT / NOT STARTED` with no approved numbered route.
The then-next joint planning discussion covers result boundaries, parameter/placeholder identity,
alias scope, source-map ownership and legality/capability/obligation handling.
Compare 14–16 real delivery Slices, with 16 the preferred initial candidate;
this is a planning preference, not an approved N=16 route. Split by one principal
invariant and a real first consumer. That handoff did not start Phase 65 implementation.

Phase 65 began its `ACTIVE` lifecycle with the successfully published Slice 1
route-lock commit. The following Slice1–15 narratives describe historical
deliveries; their natural exact-head CI conditions have been satisfied. The
[reviewed v2 product gate and N16 route](spec/phase65-project-sql-plan-product-phase-initiation-gate-source-audit-architecture-route-lock-v1.md)
adopts D65.01–D65.12 as this task's new decisions. It records all 30 gate answers,
12 question groups, 8 cross-cutting checks, three exclusive ledgers, every
Phase66–97 atom, 43 finite counterexample obligations, 11 primary-source records
and P01–P10 future exits. The v1 repository suffix denotes first publication;
it does not revive the superseded planning attachment v1.

Slice 1 changes documentation/static assurance only. Whole-project semantic
success remains required before selecting one exact TABLE/QUERY owner. Planned
binding is fixed original-value literal transport, with closed eligibility and
exact typed envelopes; no caller-rebindable query or public parameter syntax.
Each future operator delivery must retain its origins/demands and extend its
independent verifier/runtime view. Slice14 includes minimum real portable,
standalone, acquisition, relocation and installed consumers; Slice15 broadens
conformance. N16 costs two publication cycles over the compared N14 route.

Phase 64 remains `COMPLETED`, including D07-FLOAT-DEFERRED and S9-NAME-1.
Phase 65 Slice 2 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. That publication left Phase 65 Slice 3
`NEXT / NOT IMPLEMENTED` and Slices 4–16 unimplemented.
Slice 2 consumes exact completed.ok and a VERIFIED bundle plus the selected
owner, and delivers minimal scan/projection blocks, exports, source descriptors,
local origins/demands, independent verification and runtime inspection.
It adds three private production modules. No SQL emission, execution or public
API has been implemented. Its [minimal plan contract](spec/phase65-slice2-minimal-selected-scan-projection-project-sql-plan-v1.md)
also closes the missing explicit-module completed source validation by reusing
the existing argument typer and connector checker once per defining script.
An upstream source ERROR makes completed.ok false and prevents a concrete plan.
The exact empty Text literal in `postgres.table("")` and semantically valid
whitespace locators are retained without normalization. A semantically accepted
nonliteral PostgreSQL argument has typed static-source planning unavailability;
the planner does not evaluate it. Source-realization demands remain required,
and descriptor acceptance does not certify a database object or executable SQL.

Phase 65 Slice 3 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [named producer and scoped binding
contract](spec/phase65-slice3-named-producer-graph-repeated-imported-uses-scope-local-symbols-v1.md)
adds named direct-projection chains and imported/reexported sources/producers.
Each definition is retained once; each actual input use retains its own ports,
binding/origin path and scope-local symbols. Immediate producer exports remain
explicit across rename/reorder/duplicate projections. Intermediate exports,
origins and representation demands remain complete; selected visible exports
are separate. Actual block-context lookup rejects foreign scopes and roles.

Binding-level verification and inspection cover real repeated JOIN/SET inputs,
including the depth12 UNION ALL subgraph with 13 definitions and 24 uses, plus
its two wrapper definitions and two wrapper edges. This is not JOIN/SET SQL
planning: unsupported operator bodies still produce complete typed terminals,
with no concrete partial plan. Sharing does not promise evaluation once.
The Slice2 upstream source validation and exact empty/whitespace locator rules
remain unchanged. That publication left Slice4 next and Slices 5–16 unimplemented.


Phase 65 Slice 4 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. The [row scalar/LET/WHERE contract](spec/phase65-slice4-row-scalar-let-where-stage-value-planning-v1.md)
extends the same selected graph through typed scalar expressions, ordered LET
values and WHERE filters. Ordinary SELECT/LET retain existing expression type
maps; ordinary WHERE uses the existing row typer and Bool checker. Newly retained
row ERROR diagnostics reach completed.ok. Replay keeps its own input/LET context
and scalar evidence, with references retained once at the completed boundary.

Generated SELECT-block scopes are distinct from named definitions. Private
stage-value ports carry predecessor values and never enter selected visible
exports. WHERE retains SQL TRUE-only membership, nullable Bool and hidden input
dependencies; literal projections still consume their source BAG. Every expression,
operand, helper, filter and scope has mandatory origins/demands and independent
verification. Runtime queries require exact local refs. These structures do not
promise physical evaluation once, purity, target support or executable SQL.

Unary `+`/`-`, binary `+`/`-`/`*`/`%`/`and`/`or`, comparisons, IS NULL and BETWEEN follow existing
known evidence. Division keeps its unknown-type boundary; unsupported NOT syntax
and unknown callables remain rejected. Known calls without retained callable
binding authority remain typed planning limitations. At Slice4 publication, JOIN,
grouping, windows, DISTINCT/ORDER/LIMIT and SET remained whole-plan unavailable.
That publication preserved depth12 binding sharing and left Slice5 next.


Phase 65 Slice 5 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [JOIN matching and obligation contract](spec/phase65-slice5-seven-join-kinds-match-scopes-obligation-retention-v1.md)
transports INNER/LEFT/CROSS/RIGHT/FULL/SEMI/ANTI through exact pre-match inputs,
relationship base/refinement and authored ON, complete output/nulling images,
and joined LET/WHERE/scalar tails. Historical retained JOIN images and composed
prefixes share the current binding/plan seam, including hidden path producers.
Internal input requires an exact earlier JOIN output; repeated uses stay distinct.

Joined LET retains already-computed resolutions in its original namespace and
prefix without additional inference. Matching and post-JOIN scopes remain distinct.
RIGHT nulls the entire accumulated left; SEMI/ANTI right fields remain matching
and membership inputs only. Canonical named outputs and selected visible exports
stay separate from helper ports. Named/imported consumers use immediate exports.

Applicable single-match request/assessment/proof images preserve their scope,
BAG-occurrence unit, input pairs and original diagnostics. PROVED remains scoped
static evidence; LEGAL_UNPROVED retains PIE-S2337 and downstream enforcement
required. Verification does not fulfill that requirement. Origins/demands and
exact-ref inspection cover all matching and obligation inventories.

At Slice5 publication, GROUP/GLOBAL/satisfying, windows/QUALIFY,
DISTINCT/ORDER/LIMIT and SET bodies remained typed unavailable. That publication
left Slice6 next and added no SQL emission/execution or target strategy.

Phase 65 Slice 6 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [aggregate stage contract](spec/phase65-slice6-grouped-global-satisfying-block-boundaries-v1.md)
adds GROUPED/GLOBAL and admitted GROUPED-only satisfying. Complete grouping
determinants remain distinct from visible output projections: hidden/partial keys
retain GROUPED grain without an invented STRICT key, FD or GLOBAL posture.
Same-source JOIN inputs retain their exact occurrence correspondence.

Ordinary finalization retains original aggregate argument/result typing and
input/LET context. satisfying retains its original type map and complete ordered
uses alongside the unchanged target-deduplicated summary. Private group/result
ports remain separate from canonical exports; predicates consume established
results, with SQL TRUE-only membership. GLOBAL retains its one-row-on-empty-input
stage property even after false input WHERE. Existing protection, grain/pair/risk
requirements and single-match proofs remain scoped and unfulfilled by verification.

Named/imported producers feed immediate active exports into admitted consumers.
Origins/demands and independent verification cover every aggregate boundary;
exact-ref inspection exposes its ports, uses and requirements. No new semantic
rules, arbitrary scalar calls, target support or SQL execution is claimed.
At Slice6 publication, windows/QUALIFY, DISTINCT/ORDER/LIMIT and SET bodies remained unavailable.
That publication left Slice7 next; N16 stayed unchanged.

Phase 65 Slice 7 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [window/QUALIFY contract](spec/phase65-slice7-windows-named-window-qualify-staging-v1.md)
adds contextual selected/hidden window computations, named-window provenance,
private results and post-window QUALIFY with SQL TRUE-only membership.
Original selected binding retention and NEW construction-time hidden binding
preparation remain distinct. Hidden values never enter canonical exports;
rebound consumers use original IR compatibility to consume immediate active exports.
Frame/modifier/order policies and unknown IR effects retain their original objects.
Independent verification and exact-ref inspection cover bindings, scope crossings,
complete origins/demands and unchanged single-match obligations. Logical reuse
makes no physical evaluation-once or materialization claim. No SQL emission,
execution or target support is implemented.
That publication left Slice8 next; N16 stayed unchanged.

Phase 65 Slice 8 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [result-boundary contract](spec/phase65-slice8-distinct-scoped-order-static-limit-result-boundaries-v1.md)
adds visible-row DISTINCT, scoped relation ORDER and static LIMIT. Canonical
exports and result-stage ports remain distinct; the quotient excludes hidden helpers.
Original equality/type/Decimal evidence, visible-source determination and pending
hidden STRICT-FD realization survive. NEW construction-time ORDER preparation
retains actual input/LET/group/window contexts without downstream resolution.
RIGHT_LIMIT proof transport uses the actual limited right producer; LIMIT0 retains
all applicable single-match requirements and project errors. Independent verification
and exact-ref inspection require complete result boundaries, origins/demands and
canonical terminal images. No representative, target support or execution is supplied.
That publication left Slice9 next; N16 stayed unchanged.

Phase 65 Slice 9 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [SET-body contract](spec/phase65-slice9-set-query-expression-bodies-positional-ports-v1.md)
adds real non-SELECT SET bodies for all six explicit forms, ordered operands and
positional input/output maps. Canonical identities belong to each SET owner;
complete terminal export mappings preserve operand-local result boundaries.
UNION ALL retains compatible Float without an equality requirement. Exact Decimal
parent chains and EXCEPT right-side membership remain visible, together with
original source/risk/single-match requirements. Depth12 full-plan sharing keeps
13 definitions and 24 uses plus the separately counted source/result wrappers.
Independent verification and exact-ref inspection preserve binding-level claims
as a distinct product. Direct SET aggregation keeps its existing upstream limits;
admitted JOIN/SELECT-bridge aggregation paths remain available. No target support,
physical evaluation order/count or runtime fulfillment is certified.
That publication left Slice10 next; N16 stayed unchanged.

Phase 65 Slice 10 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [fixed-literal contract](spec/phase65-slice10-typed-fixed-literal-envelope-bind-use-layout-v1.md)
adds explicit PRESERVE_LITERALS / BIND_SAFE_LITERALS policy, complete contextual
literal dispositions, typed fixed-value envelope and actual slot-backed expression uses.
Original decoded values, exact numeric tags and signed zero are retained.
Structural type/connector/window/ORDER/LIMIT literals remain preserved with reasons.
Independent fixed-envelope verification checks rooted source values; fresh inspection
rejects stale policy/envelope identities and exposes mandatory representation demands.
Shared definitions and stage ports retain their existing multiplicity and obligations;
no caller rebind, SQL placeholder, target support or execution is supplied.
That publication left Slice11 next; N16 stayed unchanged.

Phase 65 Slice 11 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [requirement-report contract](spec/phase65-slice11-complete-demand-obligation-report-v1.md)
adds a complete demand/obligation report over an exact VERIFIED plan request.
Original demand occurrences, captured literal policy and envelope, and project
diagnostics retain their exact identities. Immutable exact-ref queries preserve
shared definitions, repeated uses and original proof/ancestor links.
PROVED and LEGAL_UNPROVED remain original scoped evidence; pending hidden ORDER
realization and aggregate evidence stay separate from runtime enforcement.
Target posture remains NOT_ASSESSED. Independent report verification checks
complete entries, links, category records, indexes and inspectable summary members.
The report is optional; existing plan construction and demand carriers remain unchanged.
That publication left Slice12 next; N16 stayed unchanged.

Phase 65 Slice 12 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [source-map contract](spec/phase65-slice12-forward-reverse-source-map-queries-v1.md)
adds immutable forward/reverse source-map queries over the original origin ledger.
Exact authored membership, defining source and consuming context remain distinct.
Generated reasons retain their authored causes without invented subject spans;
named-window effective correspondence does not create new authored occurrences.
Typed origin/subject endpoints and every original link occurrence remain explicit.
Half-open parser coordinates preserve escaped/non-BMP text and legacy absence.
Visited transitive explanations retain intermediate roles and shared definitions.
Independent verification and exact-ref inspection reject stale roots, policy,
envelope, sites and reverse indexes. Report interoperability uses original refs.
No source reread, new semantic lineage, target support or execution is supplied.
That publication left Slice13 next; N16 stayed unchanged.


Phase 65 Slice 13 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [target-assessment contract](spec/phase65-slice13-explicit-target-profile-requirement-assessment-v1.md)
adds explicit DATABASE target/profile assessment over the complete verified report.
Canonical compiler subpropositions, raw profile/provider lookup and declared
applicability remain separate. Missing profiles and incompatible releases remain
explicit; raw composed facts survive target mismatch. Source-family agreement
proves neither a common connection nor database availability.
Exact demand/aspect/query links preserve repeated uses and the full denominator.
All composite residuals, original enforcement/proof/risk and hidden ORDER records
remain pending; supported subsets do not certify full-plan realization.
Independent verification reuses retained static inventories without provider
reacquisition, profile recomposition, semantic reconstruction or SQL emission.
Two exact private consumers are registered in existing privacy guards; public
exports, dynamic-import detection and all other consumer boundaries remain intact.
That publication left Slice14 next; N16 stayed unchanged.

Phase 65 Slice 14 is `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on its ordinary commit. Its [portable boundary contract](spec/phase65-slice14-portable-boundary-minimal-process-integration-v1.md)
adds a distinct private typed document, original-object correspondence and
independent pure decoding. Complete plan, requirement and source-map observations
remain separate from an explicitly supplied target assessment. Pure consistency
does not authenticate runtime roots or certify database support or execution.

The original five-source phase65 probe uses the existing seed/relocation/installed matrix,
one standalone/batch renderer and import origins from the observation-producing
child. Historical 62/74 request domains remain unchanged; current totals derive
from the independent request manifest. The portable adapter is the only new
registered capability consumer. Old runtime products remain independently usable.
That publication left Slice15 next; N16 stayed unchanged.

Phase 65 Slice15 is `COMPLETED / PUBLISHED` following successful natural exact-head CI
on its ordinary commit. Its [whole selected-plan conformance contract](spec/phase65-slice15-whole-selected-plan-real-source-differential-conformance-v1.md)
extends the existing probe to 37 real-source positive cases, independent field/link
oracles, semantic/planning negatives, compact mutations and raw-input rejections.
F65S15-01 closes literal ancestry, context and report-local link consistency.
F65S15-02 transports exact provided-ordering evidence and checks its property-stage
and ORDER/result relationships. These are bounded production corrections in three
portable owners; other semantic and public contracts remain unchanged.
The original five canonical documents and seven historical family streams retain
their bytes. Actual supported/available interpreters share one invocation-local
acquisition store across the expanded reader and complete Slice14 controls.
Final checkout, relocated and installed observations use the frozen repaired candidate.
No database execution, source authenticity, redaction, target realization or
fulfilled obligations is claimed. That publication left Slice16 next; N16 stayed unchanged.

Phase65 and Slices1–16 are `COMPLETED / PUBLISHED` only upon successful natural
exact-head CI on the ordinary Slice16 audit commit. Slice16 is `COMPLETED / PUBLISHED`
only upon successful natural exact-head CI, with both Python jobs passing
authoritative/generated/golden/package checks. Its [completion audit and Phase66 handoff](spec/phase65-completion-audit-phase66-handoff-v1.md)
closes P01–P10 within the explicitly approved support domain, with
Phase65 self-owned-open = 0. It records the exact publication and repair history,
current private consumer APIs, retained limitations and established later owners.
Static traceability supports the audit; existing behavior tests supply runtime evidence.
Single portable-document limits remain separate from aggregate corpus measurements.
Legacy SQL generation remains available; the new ProjectSQLPlan pipeline does not
deliver dialect SQL AST/text, executable portable import or runtime fulfillment.
That handoff left Phase66 `NEXT / NOT STARTED`; fresh initiation and route approval were pending.
That audit authorized no Phase66 Slice implementation. Phase65 N16 is unchanged.


## Phase 66

Phase66 is `ACTIVE` and Slice1 is `COMPLETED / PUBLISHED` only upon successful
natural exact-head CI on the ordinary Slice1 commit, with both Python jobs
passing authoritative/generated/golden/package checks. The [fresh initiation
gate and route lock](spec/phase66-dialect-sql-emission-product-phase-initiation-gate-route-lock-v1.md)
adopts D66.01–D66.16 and a separate Phase66 N=16 route. That Slice1 publication left Slice2
`NEXT / NOT IMPLEMENTED` and Slices3–16 `NOT IMPLEMENTED`. Phase65 remains completed
within its approved domain; its N16, F65S15-01/F65S15-02 and publication history remain intact.

Slice1 adds documentation/static assurance only. PostgreSQL18 and MySQL8.4 have
finite planned positive/negative rule domains; PostgreSQL FULL is restricted to
reviewed builtin cross-input equality, MySQL FULL and hidden STRICT-FD ORDER are
first-version blockers. Exact physical representations, nullable Bool values,
completed SEMI/ANTI terminals, final ordering, fixed parameter uses, UTF-8 SQL
ranges and both original/generated requirement inventories retain distinct checks.

Project emit-SQL will require explicit selected owner and emission-contract input,
with a separate versioned artifact and preserved legacy SQL/CLI/JSON behavior.
Slice2 owns the separately authorized isolated target facility, stable adapters,
artifact/platform pins, recovery/cleanup and required natural CI; it first consumes
legacy-generated and independent SQL, and Slice3 onward consumes the new installed
emission pipeline. At that Slice1 checkpoint, actual target pins and database observations were not acquired.
The minimal public artifact precedes private observation/process integration in14.
At that checkpoint no lowerer or database facility was implemented and no runtime fulfillment was claimed;
E01–E10 are not satisfied by Slice1 publication. That publication did not start Slice2 automatically.


Phase66 Slice2 is `COMPLETED / PUBLISHED` only upon successful natural exact-head
CI on its ordinary publication commit: both compiler jobs, both target cells and
the strict aggregate must succeed. Its [isolated target conformance facility](spec/phase66-isolated-target-conformance-facility-v1.md)
uses the installed existing legacy compiler plus independent SQL controls;
production Python remains204 and test Python files become468. The finite manifest
has six families per target: installed generation, result control, native parameters,
diagnostics, same-session recovery, and privilege/owned cleanup.

The target pins distinguish PostgreSQL18.6-bookworm and Oracle Community Server8.4.12
from Docker Hub's separate distribution channel, index/platform/config identities
and actual server builds. Psycopg3.3.5 binary/RawCursor and Connector/Python26.7.0
pure prepared execution are test-only. Default pytest remains offline; real targets
require the explicit runner, fixed pins and owned evidence directory. Both complete
receipts, same-child installed origins, actual submitted SQL/parameters, complete
observations and known successful cleanup are required.

The original compiler matrix and four gates remain intact. Separate PostgreSQL/MySQL
cells and an always-evaluated aggregate reject failed/cancelled/skipped/missing or
empty outcomes; run-scoped raw JSON artifacts use strict digest verification.
That Slice2 publication left Slice3 `NEXT / NOT IMPLEMENTED` and Slices4–16
`NOT IMPLEMENTED`; it added no new ProjectSQLPlan lowering, project emit-SQL,
result contract or product executor. N66 remains16.

Phase66 Slice3 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with both compiler jobs, both target cells and the strict aggregate. Its
[scan/projection contract](spec/phase66-slice3-minimal-source-realization-scan-projection-emission-v1.md)
adds exact explicit source realization, independent AST/bytes/requirements/ranges
verification, three-branch public artifact serialization and installed target
consumption through an independent decoder. Default pytest remains offline.
That Slice3 publication left Slice4 `NEXT / NOT IMPLEMENTED` and Slices5–16
`NOT IMPLEMENTED`. N66 remains16. Its handoff stated: Do not start Slice4 automatically.
Public project emit CLI, parameter lowering and product execution remain unimplemented.

Phase66 Slice4 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with both compiler jobs, both target cells and the strict aggregate. Its
[named producer contract](spec/phase66-slice4-named-shared-producer-scopes-terminal-output-emission-v1.md)
adds exact definition/use/terminal layouts and installed named/imported/reexported
field-projection chains with independent public decoding. Repeated JOIN/SET uses
and ordinary/rebound/completed ORDER carriers are structural-only BLOCKED witnesses.
The R03 scheduling amendment is newly authorized by the Slice4 task, not by Slice3 PASS.
R03 outstanding joint execution: Slice7 repeated/shared JOIN; Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
These remain mandatory for phase-completion audit; separate queries or blocked documents
do not satisfy them. R03 target conformance is not complete. Default pytest remains offline.
That Slice4 publication left Slice5 `NEXT / NOT IMPLEMENTED` and Slices6–16
`NOT IMPLEMENTED`. N66 remains16. Its handoff stated: Do not start Slice5 automatically.

Phase66 Slice5 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[fixed-value/native transport contract](spec/phase66-slice5-fixed-values-physical-type-anchors-server-parameter-use-mapping-v1.md)
adds original Bool/Int/finite-Float/Text leaf/sign emission, exact type anchors,
slot/use/native argument mapping, literal-origin outputs and independent public decoding.
The pinned MySQL low-level adapter replaces query-purpose cursor preprocessing; the old
cursor rewrite witness and every failed prerequisite remain historical evidence.
A–S19 cases/46 public documents per target include30 VERIFIED,3 INPUT_REJECTED,13 BLOCKED;
component mapping and native controls remain separate from installed-query evidence.
R03 outstanding joint execution: Slice7 repeated/shared JOIN; Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
Phase66 remains `ACTIVE`; Slice6 is `NEXT / NOT IMPLEMENTED`; Slices7–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice6 automatically. No general scalar/LET/WHERE/ON/JOIN/ORDER/SET,
public project emit CLI, caller rebind, general result decoder or product executor is added.

Phase66 Slice6 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[row scalar/LET/WHERE/ON contract](spec/phase66-slice6-row-scalar-let-where-on-context-emission-v1.md)
adds admitted typed row expressions, ordered LET stage bodies, TRUE-only filtering and
real pre-match ON context checking over single-input direct/named/imported TABLE/QUERY
bodies. Admitted nodes are exact field/LET references, existing literals/parameters,
unary signs, signed-Int `+` `-` `*`, approved same-logical-type comparisons,
`is null`/`is not null` and Boolean `and`/`or`; scalar Bool stays three-valued and only
a predicate ROOT consumes TRUE. A finite emission-local interval is checked at every
node against the actually selected physical type, so an overflowing intermediate is
rejected even when the final result would fit. The old single-projection shapes keep
their exact SQL bytes. `where_later` and `producer_filter` migrate from the
not-yet-implemented WHERE blocker to independently checked successful queries.
T–V22 cases/61 public documents per target include39 VERIFIED,3 INPUT_REJECTED,19 BLOCKED;
the nine ordered three-valued AND/OR pairs are witnessed on both real targets.
R03 outstanding joint execution: Slice7 repeated/shared JOIN; Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
Phase66 remains `ACTIVE`; Slice7 is `NEXT / NOT IMPLEMENTED`; Slices8–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice7 automatically. Whole JOIN construction and execution,
grouping, windows, DISTINCT, ORDER/LIMIT, SET, public project emit CLI, caller rebind,
general result decoder and product executor are not added.

The Validation/Test Performance Optimization Interlude III interrupts Phase66 for
exactly one corrective Slice and advanced no part of it. It left Slice7 at its
frozen checkpoint and changed no byte of its preserved candidate. Interlude III
Slice1 is a validator concurrency safety correction. The resource-aware policy
adopted by Interlude Slice5 priced every xdist worker at 512 MiB, selected `-n 15`
and then `-n 17` on the current 20-CPU guest, and the real differential/acquisition
workload exhausted both RAM and 48 GiB of swap with one worker at about 6.44 GiB
RSS, memory PSI `full avg10` at 28.81%, a VMBus page-allocation failure and global
OOM. The [memory-safe xdist ceiling decision](spec/validation-performance-interlude-iii-slice1-memory-safe-xdist-ceiling-decision-v1.md)
adds `PYTEST_MAX_RESOURCE_WORKERS = 4` as a fourth term of the existing minimum and
supersedes only the Slice5 sufficiency clause, retaining every Slice5 measurement as
historically correct. One controlled calibration at four workers passed 15035 tests
with minimum `MemAvailable` 8.375 GiB, zero swap delta, memory PSI `full avg10` peak
0.00% and no OOM, page-allocation or VMBus event, while ordinary workers still peaked
at 831–1289 MiB, or 1.62x–2.52x the retained 512 MiB budget. The 512 MiB heuristic,
the reserve, CPU/affinity/cgroup capacity, explicit `--pytest-workers` /
`--pytest-dist` / `--pytest-maxprocesses` semantics, `loadfile` and the serial
fallback are all retained, and the authoritative no-override command is unchanged and
now resolves `-n 4` naturally. No adaptive scheduler, telemetry store, environment
variable, CLI option or workflow override is added. Interlude III Slice1 is
`COMPLETED / PUBLISHED` only upon successful natural exact-head CI with Python3.12 and
Python3.13. It changes no production source, public contract, workflow or generated
artifact, and deliberately adds no lifecycle-table row: it is a validator safety
correction projected into documentation, not a Phase-66 Slice.

Phase66 Slice7 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[value bridge/JOIN/EXISTS contract](spec/phase66-slice7-value-bridge-join-exists-outer-nulling-terminal-output-emission-v1.md)
emits one generated SELECT per JOIN occurrence over physical sources, named/imported
producers and an accumulated predecessor, with capture-free `m{n}` input aliases, the
ordered effective ON of retained relationship equalities then the authored predicate,
and EXISTS/NOT EXISTS around the complete right terminal with a closed generated
sentinel. A published port keeps its carrier's storage and value domain and only gains
the possibility of NULL; a declared source field keeps its own domain. Only a
matched-pairs INNER narrows a nullable carrier, and only for a direct comparison
operand of a top-level AND conjunct. An authorized upstream current-route compatibility
rule makes an ordinary scalar/literal/LET producer transportable through a JOIN, so the
promised right-side literal marker, computed value and LET result now become NULL on an
unmatched LEFT row; becoming transportable grants no relationship-endpoint or M1/M2/M4
guarantee, and that precise upstream negative is retained.
PostgreSQL admits all seven kinds inside their approved domains including restricted
FULL; MySQL FULL stays `PIE-B1003 mysql_full_join_approved_non_support` with no usable
SQL while its neighbouring kinds still emit. The denominator is
W–V25 cases/69 public documents per target and splits by target for the first time:
postgres49 VERIFIED,3 INPUT_REJECTED,17 BLOCKED; mysql48 VERIFIED,3 INPUT_REJECTED,18 BLOCKED.
`self_join` and `match_join` migrate from the not-yet-implemented JOIN blocker to
independently checked successful queries with their own typed BAG oracles.
R03 outstanding joint execution: Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
R11/C09 outstanding membership differences: Slice8 GROUPED/GLOBAL; Slice9 window/QUALIFY; Slice10 LIMIT0/LIMIT1; Slice11 SET.
Phase66 remains `ACTIVE`; Slice8 is `NEXT / NOT IMPLEMENTED`; Slices9–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice8 automatically. Grouping, windows, QUALIFY, DISTINCT,
ORDER/LIMIT, SET, public project emit CLI, caller rebind, general result decoder and
product executor are not added.

Phase66 Slice8 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[grouped/global aggregate contract](spec/phase66-slice8-grouped-global-satisfying-aggregate-emission-v1.md)
emits native GROUPED and GLOBAL aggregation as its own generated stage inside the closed
schedule input terminal, ordered LET, one WHERE, aggregation, satisfying and the exact
visible projection. `GROUP BY` binds the actual input expression, never an output alias
or a numeric ordinal, and a constant-valued determinant groups by its established
producer port; GLOBAL emits no `GROUP BY`. ONLY_FULL_GROUP_BY stays on with no
`ANY_VALUE`, representative row, extra grouping key or session-rule repair.
R13 delivers `count()` as `COUNT(*)`, `count(field)` as `COUNT(column)`,
`count_distinct(field)` as `COUNT(DISTINCT column)` and `min`/`max` on an admitted direct
V01 field. A count result is non-null inside R13's declared signed64 premise rather than
inferred from its argument's value range, and an extreme value is nullable even over a
non-null column because an empty or all-null input has none. `sum`/`avg` keep one exact
typed blocker `PIE-B1003 sum_avg_result_realization_rule_not_reviewed_in_phase66` in
direct and hidden right-producer positions alike. GROUPED empty input yields zero groups,
GLOBAL empty input still yields one row, and a false pre-input filter does not erase it;
all-null rows differ from no rows. satisfying is one deterministic post-aggregation
predicate stage over the established result columns, so its aliases, repeated references
and the unique aggregate-LET reference are uses of one already-established port rather
than new computations; source-level GLOBAL+satisfying stays rejected while a named GLOBAL
producer filtered by an ordinary consumer is the supported composition. An authorized
narrow upstream completion route now admits a fully verified GROUPED/GLOBAL no-JOIN
producer onto the current-input route, so SEMI/ANTI and outer JOIN consume the complete
aggregate right terminal and an unmatched grouped count becomes NULL instead of a
recomputed zero; the window exclusion, the old scalar route and the joined field-aggregate
grain requirement are all retained, and the two Slice7 later-owner exclusion fixtures are
rewritten in the real accepted surface because both had previously failed at parse.
The denominator is V–Z35 cases/107 public documents per target:
postgres81 VERIFIED,3 INPUT_REJECTED,23 BLOCKED; mysql79 VERIFIED,3 INPUT_REJECTED,25 BLOCKED.
R03 outstanding joint execution: Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
R11/C09 outstanding membership differences: Slice9 window/QUALIFY; Slice10 LIMIT0/LIMIT1; Slice11 SET.
Phase66 remains `ACTIVE`; Slice9 is `NEXT / NOT IMPLEMENTED`; Slices10–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice9 automatically. Windows, QUALIFY, DISTINCT,
ORDER/LIMIT, SET, public project emit CLI, caller rebind, general result decoder and
product executor are not added.

The Phase66 target-facility Docker image identity compatibility interlude is a
test-infrastructure corrective delivery between Slice8 and Slice9 and is not a numbered
Slice. Local target-conformance execution had stopped because the facility required the
Docker image object ID to equal the pinned `config_digest`, which is the historical image
store's representation; a containerd-backed store reports the acquired platform manifest
digest there instead, so both pinned targets failed acquisition while the same checked-in
pins kept passing natural CI. The [image identity compatibility contract](spec/phase66-target-facility-docker-image-identity-compatibility-v1.md)
verifies whichever immutable identity the applicable Docker inspection contract actually
exposes — the pinned `platform_digest` through a well-formed image target descriptor, or
the pinned `config_digest` through the historical image ID — with no value-based fallback,
no try-one-then-the-other behavior and fail-closed rejection of a malformed or unrecognized
response, and it binds the owned container to the exact runtime image object validated
during that acquisition instead of to `config_digest`. `platform_digest` and
`config_digest` remain two distinct reviewed identities. The checked-in target pins, the
reviewed PostgreSQL/MySQL distributions and server builds, the Docker daemon
configuration, the CI workflow, the receipt format and every Pietto compiler/product
semantic are unchanged. Phase66 remains `ACTIVE`, Slices1–8 remain
`COMPLETED / PUBLISHED`, Slice9 remains `NEXT / NOT IMPLEMENTED`, N66 remains16 and no
Slice9 implementation occurred.

The Validation/Test Performance Optimization Interlude IV evaluated a four-way CI pytest
sharding decomposition between Slice8 and Slice9 and returned
`NO_GAIN - CI SHARDING NOT PUBLISHED`; it is not a numbered Slice, natural CI keeps its
existing monolithic Python3.12/3.13 validation model, and no executable sharding artifact
is retained. The [CI sharding no-gain record](spec/validation-performance-interlude-iv-slice1-ci-horizontal-sharding-and-gate-decomposition-v1.md)
is a closed decision record rather than documentation for a live feature. The experiment
was correctness-preserving: four shards each passed and conserved the exact denominator at
89 + 4772 + 4156 + 6400 = 15417, with union completeness, pairwise disjointness and
node-count conservation verified inside every cell, and with no memory-safety regression.
It was rejected because every independent pytest invocation pays a run-level shared
acquisition floor of approximately `470.64s`, which is 57.1% of the 824.10s complete local
wall and therefore already above the 55% adoption ceiling; a CI shard is an independent
invocation, so sharding multiplies that floor instead of dividing it. The decisive
counterexample is one test file costing about 1.24s inside the complete run and about
471.88s executed as its own pytest run, which shows that per-file duration weights model
the wrong cost function for this suite. The dominant owners are four single unparametrized
sweep nodes of about 466.53s, 460.77s, 449.81s and 326.34s, and nine differential
consumers carrying roughly 86.43% of summed serial work. The durable conclusion is that
run cost is a shared invocation floor plus selected semantic work, so more CI shards are
not currently a solution and no extra shards, workers, scheduler change or arbitrary file
splitting is recommended until that floor falls; `PYTEST_MAX_RESOURCE_WORKERS = 4` and the
`loadfile` policy are unchanged and `scripts/validate.py` is byte-identical. Horizontal
sharding may be reconsidered only after a separately authorized optimization brings both
the floor and the largest indivisible sweep to roughly `375s` or below on re-profiled
evidence; this closure authorizes no such work and rewrites no completed Phase63/64/65
audit identity. Like Interlude III it deliberately adds no lifecycle-table row. Phase66
remains `ACTIVE`, Slices1–8 remain `COMPLETED / PUBLISHED`, Slice9 remains
`NEXT / NOT IMPLEMENTED`, N66 remains16 and no Slice9 implementation occurred.

Phase66 Slice9 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[admitted window contract](spec/phase66-slice9-admitted-windows-named-windows-frames-qualify-emission-v1.md)
emits the eleven admitted R14/R15 identities over their exact pre-window input, with
PARTITION BY, the retained window ORDER direction, ROWS and RANGE finite static bounds,
offset RANGE only under its single non-null Int key premise, and a native WINDOW clause
whose generated `w0` symbols are capture-safe so two uses of one declaration share one
definition while two declarations never merge. Every window result publishes its own
physical representation instead of inheriting an input's: ranking results are the
target's own non-null signed64, a bucket result is the non-null integer width that target
returns (int4 on PostgreSQL, a bigint on MySQL), distribution results are its own double
through the V06 boundary, and navigation and frame-sensitive results carry their value argument and
gain only the possibility of NULL. QUALIFY is the outer TRUE-only filter over established
window ports; it never moves before the window, never recomputes it, and a hidden result
filters rows without entering the public schema, while a selected and a hidden sibling
with identical spellings remain two computations. PostgreSQL additionally realizes GROUPS
and EXCLUDE; MySQL keeps `window_frame_groups_approved_non_support_on_mysql` while its
adjacent ROWS and RANGE windows still emit, and IGNORE NULLS and FROM LAST stay exact
typed blockers on both targets with no emulation. An authorized narrow upstream route now
transports a fully completed window/QUALIFY producer onto the current-input route, so
aggregate->window, JOIN->window and window->outer-JOIN compose and an outer-nulled window
value becomes NULL as a port rather than being recomputed above the JOIN; lineage status,
`PIE-S2333` and every relationship boundary are unchanged, and transportability grants no
relationship-endpoint or M1/M2/M4 guarantee. Slice9 closes the window/QUALIFY member of
R11/C09: SEMI and ANTI wrap the complete right terminal with its own window and QUALIFY,
and the right's selected or hidden result never reaches the left schema. The denominator
is 43 cases/119 public documents per target: postgres90 VERIFIED,3 INPUT_REJECTED,26
BLOCKED; mysql87 VERIFIED,3 INPUT_REJECTED,29 BLOCKED.
R03 outstanding joint execution: Slice10 ordinary/rebound/completed ORDER and ORDER/LIMIT sharing; Slice11 repeated UNION ALL and two import facades.
R11/C09 outstanding membership differences: Slice10 LIMIT0/LIMIT1; Slice11 SET.
Phase66 remains `ACTIVE`; Slice10 is `NEXT / NOT IMPLEMENTED`; Slices11–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice10 automatically. DISTINCT, ORDER/LIMIT, SET, public
project emit CLI, caller rebind, general result decoder and product executor are not added.

Phase66 Slice10 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[result-boundary contract](spec/phase66-slice10-distinct-order-limit-result-boundaries-emission-v1.md)
emits native DISTINCT over exactly the visible positional tuple after projection, the
three relation ORDER carriers (ordinary, rebound and completed) as separately classified
carriers over exact established value ports, and the static LIMIT at the result boundary,
in one result body per definition whose SQL evaluation order is the retained plan order
`visible projection -> DISTINCT -> relation ORDER -> LIMIT -> terminal`. A hidden window
result, a hidden grouping determinant and a hidden ORDER helper never enter the quotient
or the public tuple; a LET-established constant key is a value column and never an
ordinal; the authored NULL posture is unspecified, so no NULLS spelling and no MySQL
discriminator is generated and each target's native posture is observed separately.
The hidden STRICT-FD ORDER stays `hidden_strict_fd_order_approved_non_support` while
its visible-key neighbour succeeds; a computed ORDER tree and a Float key are exact typed
blockers, and Float DISTINCT remains the upstream `PIE-S2339` error. A non-final
definition keeps its ORDER/LIMIT inside its own CTE, so `LIMIT 1` then a filter is empty
while the filter then `LIMIT 1` yields one row, and every named use, JOIN input and
SEMI/ANTI right side binds the post-LIMIT terminal. Slice10 closes the R03 ORDER
carriers and ORDER/LIMIT sharing members and the R11/C09 LIMIT0/LIMIT1 member without
any upstream completion change. The denominator is 50 cases/141 public documents per
target: postgres112 VERIFIED,3 INPUT_REJECTED,26 BLOCKED; mysql109 VERIFIED,3
INPUT_REJECTED,29 BLOCKED.
R03 outstanding joint execution: Slice11 repeated UNION ALL and two import facades.
R11/C09 outstanding membership differences: Slice11 SET.
Phase66 remains `ACTIVE`; Slice11 is `NEXT / NOT IMPLEMENTED`; Slices12–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice11 automatically. SET lowering, OFFSET, FETCH, DISTINCT ON,
public project emit CLI, caller rebind, general result decoder and product executor are not added.

Phase66 Slice11 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[SET-form contract](spec/phase66-slice11-six-set-forms-positional-types-operand-local-boundaries-v1.md)
emits the six native SET forms with their explicit quantifier as one unit per SET
definition, spelling the source-order left fold with explicit grouping and keeping every
nested SET as its own CTE, so precedence never reassociates an authored nesting. Every
operand is a wrapper SELECT over its producer's complete terminal, corresponding columns
align by position with the first-authored labels and SET-owned identities, and each
output's physical representation is independently re-derived: width-equal Int with merged
exact ranges, identical Bool/Text/Decimal storage and premises, the published
operation-specific nullability rule, and finite Float transport through UNION ALL only.
ORDER, LIMIT and DISTINCT stay inside their operand and an outer consumer keeps its own
clauses above the SET; a physical representation mismatch between individually valid
operands is `set_column_physical_representation_mismatch`, and Float equality forms,
arity and logical-type mismatches remain the upstream `PIE-S2344`/`PIE-S2342`/`PIE-S2343`.
Slice11 executes the last R03 members, the repeated UNION ALL graph and the two import
facades, through the installed pipeline on both targets, and closes the last R11/C09
member: SEMI and ANTI wrap the complete right SET terminal. No upstream completion route
changed. The denominator is 60 cases/181 public documents per target: postgres150
VERIFIED,3 INPUT_REJECTED,28 BLOCKED; mysql147 VERIFIED,3 INPUT_REJECTED,31 BLOCKED.
R03 outstanding joint execution: none.
R11/C09 outstanding membership differences: none.
Phase66 remains `ACTIVE`; Slice12 is `NEXT / NOT IMPLEMENTED`; Slices13–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice12 automatically. BY NAME, implicit quantifiers, common-type
inference, SET-local ORDER/LIMIT, public project emit CLI, caller rebind, general result
decoder and product executor are not added; Slice11 completion is not Phase66 completion.

Phase66 Slice12 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[complete-artifact contract](spec/phase66-slice12-complete-emission-artifact-dual-denominator-sql-range-queries-v1.md)
closes the emission artifact across the admitted Slice3–11 shapes without a new
representation: one private immutable inspection view binds the exact verified runtime
artifact to its prepared request only after the complete verifier passes, and refuses
malformed, stale, foreign and decoded-document roots. Both requirement denominators stay
independently re-enumerated from the retained plan demands and from the actual generated
SQL structures, with every premise an exact retained declaration root, so removing one
entry, removing matching entries from both lists, duplicating, reordering or substituting
a foreign subject or a rule-to-rule reference is refused. Forward SQL-range lookup from
an exact subject or origin returns all its token events and expression overlays with
their retained source associations; reverse lookup takes a byte position
(`start <= p < end`) or a nonempty half-open byte interval and returns every overlapping
range in retained rendering order, tokens before overlays, rejecting Bool-as-int,
negative, reversed and out-of-buffer coordinates. The installed emission probe exercises
the view in the generation child over every document before export, and the required
same-child origins include `project_sql_emission_inspection`. The denominator is
unchanged: 60 cases/181 public documents per target: postgres150 VERIFIED,3
INPUT_REJECTED,28 BLOCKED; mysql147 VERIFIED,3 INPUT_REJECTED,31 BLOCKED.
Phase66 remains `ACTIVE`; Slice13 is `NEXT / NOT IMPLEMENTED`; Slices14–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice13 automatically. The public project emit-SQL CLI, the
private observation format, database error-position mapping, caller rebind, general
result decoder and product executor are not added; Slice12 completion is not Phase66
completion.

Phase66 Slice13 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[project emit-SQL CLI contract](spec/phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md)
adds the installed public command `pietto emit-sql --project PATH --module LOGICAL_MODULE
--kind {table,query} --name NAME --dialect {postgres,mysql} --emission-contract FILE`, which
defaults to `--format json` and `--literal-policy preserve`, selects exactly one current
declaration occurrence by logical module, declaration kind and name, reads the emission
contract once as a normalized project-relative path through the pinned-root open contract
with the 1 MiB ceiling enforced while reading, and reuses the existing plan, emission,
verification and serialization owners so that every public document is byte-identical to
the installed API artifact for the same input. JSON stdout is the serializer's single
document; text is a labeled presentation of the already-serialized data with the complete
SQL, fixed values and parameter uses; `--output` publishes the same JSON artifact through a
same-directory temporary file and one atomic replacement only for VERIFIED, refusing the
configuration, every project source, the contract and their hard, symbolic and normalized
aliases; a stdout failure after replacement is reported without rolling the file back.
Legacy single-file emit-sql, CLI JSON v1 and project check JSON v2 are unchanged. The
installed console is exercised by the package smoke as a real subprocess and by the target
facility's new `CLI_console_emission` case through the isolated installed interpreter, whose
required same-child origins add `pietto.cli` and `project_sql_emission_cli`. The denominator
is 61 cases/187 public documents per target: postgres154 VERIFIED,4 INPUT_REJECTED,29
BLOCKED; mysql151 VERIFIED,4 INPUT_REJECTED,32 BLOCKED.
Phase66 remains `ACTIVE`; Slice14 is `NEXT / NOT IMPLEMENTED`; Slices15–16 remain `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice14 automatically. The private observation format, database
error-position mapping, caller rebind, SQL-only BIND export, general result decoder and
product executor are not added; Slice13 completion is not Phase66 completion.

Phase66 Slice14 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[private emission observation contract](spec/phase66-slice14-private-emission-observation-process-integration-v1.md)
adds the private `pietto.sql-emission-observation.v1` document over the complete verified
emission artifact. `project_sql_emission_portable` exports it from the exact runtime artifact
and its request through the existing read-only verifier and independently checks
correspondence by binding every record back to exactly one runtime object and comparing the
existing public artifact projection and the Slice12 inspection view;
`project_sql_emission_pure_boundary` decodes it data-only against the closed
`project_sql_emission_portable_schema`, checks the documented token, range, value and
dual-denominator relations and returns an immutable range-lookup view. Pure consistency is
not authenticity. All 297 VERIFIED generation inputs export, correspond and decode with
byte-identical canonical re-encoding. The first `phase66` differential process family runs
through the existing matrix acquisition in checkout, relocated and installed-wheel cells with
standalone and forward/reverse batch byte parity and same-child origins of the three new
modules, adding six requests per available interpreter and no cells. The database
denominator is unchanged: 61 cases/187 public documents per target: postgres154 VERIFIED,4
INPUT_REJECTED,29 BLOCKED; mysql151 VERIFIED,4 INPUT_REJECTED,32 BLOCKED; no private
document enters a receipt.
Phase66 remains `ACTIVE`; Slice15 is `NEXT / NOT IMPLEMENTED`; Slice16 remains `NOT IMPLEMENTED`.
N66 remains16. Do not start Slice15 automatically. Database error-position mapping, caller
rebind, SQL-only BIND export, general result decoder and product executor are not added;
Slice14 completion is not Phase66 completion.

Phase66 Slice15 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI
with Python3.12,Python3.13,both target jobs and the strict v2 aggregate. The
[expanded target, differential and metamorphic conformance contract](spec/phase66-slice15-expanded-target-differential-metamorphic-conformance-v1.md)
adds the target case `M_metamorphic_composition`: an executed JOIN chain whose RIGHT JOIN
unit reads the preceding LEFT JOIN unit, and two UNION ALL forms with one NULL-dropping
filter over the union or inside its operands. Predecessor JOIN inputs are reachable through
in-definition JOIN chains; the Slice14 statement that only multi-hop paths produce them is
corrected, and two-hop paths stay `BLOCKED`. Ten metamorphic law families (literal policy,
alpha renaming and context, BAG duplication, filter over BAG union, SEMI/ANTI partition,
result-stage noncommutation, emptiness, SET nesting and position, window peers and reuse,
outer null extension) run over every full target run's own VERIFIED submissions without
reading case oracles or adding receipt bytes; a violation is an `UNRESOLVED_ATTRIBUTION`
case-execution failure. Coordinated AST, SQL and requirement drift and an injected
constructor fault meet only the independent plan correspondence. By explicit decision the
receipt ceiling is 33 MiB; receipt v2 is otherwise unchanged. The denominator is 62
cases/190 public documents per target: postgres157 VERIFIED,4 INPUT_REJECTED,29 BLOCKED;
mysql154 VERIFIED,4 INPUT_REJECTED,32 BLOCKED.
Phase66 remains `ACTIVE`; Slice16 is `NEXT / NOT IMPLEMENTED` and audit-only.
N66 remains16. Do not start Slice16 automatically. Database error-position mapping, caller
rebind, SQL-only BIND export, general result decoder and product executor are not added;
Slice15 completion is not Phase66 completion.

The Phase66 pre-Slice16 completion corrective closure is an unnumbered corrective
delivery between the Slice16 HOLD and the reissued Slice16 audit, and is not a numbered
Slice. It is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI on its
ordinary commit with Python3.12, Python3.13, both target jobs and the strict v2 aggregate.
Its [corrective closure contract](spec/phase66-pre-slice16-completion-corrective-closure-v1.md)
repairs two audit-discovered Phase66 defects: a named window declaration no longer shares
one generated definition across distinct use-local specifications (G1), and
R15-INT-OFFSET-V1 keeps every finite frame offset an exact signed64 count or distance and
every RANGE threshold an exact signed64 value, with two new generated R15 requirements per
applicable use (G3). It closes the restricted PostgreSQL FULL NULL-key minimum positive,
nullable navigation identity, PostgreSQL inheritance/partition/view row domains and
bind-safe structural LIMIT witnesses with evidence only (G2, G4–G6). Its first MySQL full
run found that window value results copied their input's width, so each such result now
follows its target's own rule, MySQL's materialized width (G7) and PostgreSQL's
`anycompatible` lag/lead default width (P), with a default-enclosing interval on both
targets. The closure also adds one new explicit MySQL boundary (B1): Bool-valued
`first_value`, `last_value`, `nth_value`, `lag` and `lead` are `PIE-B1002`
`mysql_bool_window_result_representation_not_supported_in_phase66`, leaving accurate
MySQL Bool window results to a later MySQL-depth decision. The denominator is 63
cases/195 public documents per target: postgres162 VERIFIED,4 INPUT_REJECTED,29 BLOCKED;
mysql158 VERIFIED,4 INPUT_REJECTED,33 BLOCKED; the receipt ceiling stays 33 MiB.
Phase66 remains `ACTIVE`, Slices1–15 remain `COMPLETED / PUBLISHED`, Slice16 remains
`NEXT / NOT IMPLEMENTED` and its prior attempt stays HOLD pending a new baseline-bound
audit, N66 remains16, Phase67 is not started and the package remains 0.1.0.


The separately authorized post-publication residual supplement to `fa44de88` restores
admitted MySQL literal/aggregate window carriers (R-A), independently checks row result
images (R-B), and consumes multiple window-owning definitions with exact scoped identities
(R-C). The predecessor's successful CI `35950488233` is preserved; acceptance of the
successor requires its own fresh compiler/package and full target gates, natural exact-head
CI and strict raw receipts. B1 remains approved. The full manifest extends the existing
`A_window_frame/range` oracle while retaining 63 cases/195 documents and the 33 MiB ceiling.
See the [current corrective disposition](spec/phase66-pre-slice16-completion-corrective-closure-v1.md#post-publication-residual-supplement).
Phase66 remains ACTIVE; Slice16 requires a new audit, Phase67 is NOT STARTED, N66=16 and
package/CLI remain 0.1.0. No phase-start discussion or Slice planning is performed here.


At the historical S1 handoff, Validation/Test Performance Optimization Interlude V was `ACTIVE`. Its
[Slice1 local runtime OOM emergency guard](spec/validation-performance-interlude-v-slice1-wsl-oom-emergency-guard-v1.md)
is `COMPLETED / PUBLISHED` only after its ordinary sealed publication and successful
natural exact-head CI. It adds local emergency protection, not performance acceleration;
startup worker selection, the four-worker ceiling, loadfile, CI behavior and target
semantics remain unchanged. Slice1 当时尚未批准后续 Slice 或总数；当前三-Slice route
已由 S2 dispatch 明确批准。此前的 Phase66 ACTIVE、Slice16 pending fresh audit 是历史，
已被完成审计的发布关闭。Phase67 规划已接受，实现仍未开始；N66=16，package/CLI remain 0.1.0。
该调度边界已由 S3 dispatch supersede；当前 closure 条件见 current route。


## Phase66 G8 native window membership evidence

[Unnumbered G8 evidence closure](spec/phase66-pre-slice16-g8-window-qualify-native-membership-evidence-closure-v1.md)
补齐 R11/C09 的 native window/QUALIFY membership witness；原 Slice16 re-audit HOLD 是
证据缺口，发现时没有证明 product defect。只加强 A_window_qualify 的两个既有 variants：
selected→SEMI、hidden→ANTI，完整 right terminal 决定 membership，最终只输出左列。
独立 BAG 分别为 [0,1] 与 [BIG,BIG]，F9 同时检查分区、disjoint supports 和独立 ranking。
63 cases/195 documents、189 API+6 console、原 status counts 和33 MiB ceiling 全部不变。

G8 已由 `3b6351bae5f3a33641362edf1895746c5949022e` 与 natural CI `35988785626`
（push/main/attempt1/success）及 strict raw receipt verification 完成发布。
G8 publication left Phase66 ACTIVE and Slice16 requiring a fresh re-audit;
its prior HOLD remains history。本次 Slice16 复审的条件性完成见 completion audit。
N66=16，package/CLI=0.1.0。Phase67 NOT STARTED；v4 planning accepted candidate, not activated。
G8 历史交付当时选择先完成 evidence closure、再返回 Slice16 审计；
Interlude V Slice1 COMPLETED / PUBLISHED，future slices NOT AUTHORIZED / NOT STARTED。
不启动 Phase67，不重新贴回旧 HOLD candidate。
