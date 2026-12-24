[dsd-measure](../../README.md) › [Documentation](../README.md) › [audio-verify](README.md) › Disclosure policy

# Disclosure policy

`audio-verify` finds decoder bugs, some of which are security bugs (memory errors, out-of-bounds reads, denial of service on crafted input). This is how we handle them. It applies to bugs we find in other people's code and to bugs reported in ours.

## A problem we find in someone else's code

1. **A correctness bug with no security effect** (a wrong sample, a wrong error): we open a public issue on the project, with a minimal file and the expected result.
2. **A problem that may be a security issue** (a crash, hang, out-of-bounds access or memory-safety fault on crafted input): we report it **privately first**, through the project's security contact or its private advisory form on the hosting site. If there is neither, we ask a maintainer for a private channel without giving details. We do not open a public issue and do not put the input file in public.
3. We offer **90 days** from the private report to a fix. We extend it on request when the maintainer is working on it. We do not publish details before a fix is released, or before the period ends if there is no answer.
4. For a Rust crate with a security issue, once a fix is released (or the period ends), we file a **RustSec advisory** for the affected versions, with the maintainer's agreement on the wording when they respond. We credit the maintainer's fix, not blame.
5. The same for other ecosystems: we use that ecosystem's own advisory route.

## A problem in audio-verify or dsd-measure

Do not open a public issue. Use the repository's **Security** tab, **Report a vulnerability**, as in [SECURITY.md](../../SECURITY.md). We acknowledge in 7 days and aim to fix in 90. The built-in test files are in scope.

## If results are published

The [results page](results.md) lists a project's name and outcome. A failure is listed only after the project has had the chance to respond to a private report, and an unfixed security finding is never listed.

## Conformance files

Test files come only from sources whose licence lets us redistribute or fetch them; each is listed with its source and licence. If you hold rights to a file and want it removed, use the same private route.

## See also

- [audio-verify](README.md)
- [Security policy](../../SECURITY.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
