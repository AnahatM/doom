# Security policy

Doom is pre-release research software. It has not been audited. Do not rely on it in production.

A way for an accepted program or a judged artifact to break a guarantee in SPEC.md section 1.1 is
a security bug. So is any input that crashes the judge or the runtime instead of producing a
`DOOMED` exit.

Please do not open a public issue for a security bug. Report it privately with GitHub's form:
<https://github.com/doom-lang/doom/security/advisories/new>. You need a GitHub account, and only the
maintainers see the report. Include the source or artifact, the command line, and the guarantee you believe is broken.
