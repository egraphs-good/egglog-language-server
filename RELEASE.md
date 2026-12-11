# Releasing Egglog for VS Code

The extension ID is `egraphs-good.egglog-language`. The first release is
`0.1.0`.

## One-time setup

1. In the [Visual Studio Marketplace publisher portal](https://marketplace.visualstudio.com/manage),
   open the `egraphs-good` publisher and create a Trusted Publishing policy.
   Use **GitHub Actions**, repository owner `egraphs-good`, repository
   `egglog-language-server`, and workflow `release.yml`. Leave the environment
   field empty. The workflow obtains a short-lived publishing credential via
   OIDC. See the [VS Code publishing guide](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#publish-with-github-actions-and-trusted-publishing).
2. For optional Open VSX publishing, set up the `egraphs-good` namespace and a
   publishing token using the [Open VSX publishing guide](https://github.com/eclipse-openvsx/openvsx/wiki/Publishing-Extensions).
   Add it as `OVSX_PAT` in the [repository's Actions secrets](https://github.com/egraphs-good/egglog-language-server/settings/secrets/actions).
   The workflow skips Open VSX when that secret is unset.

## Publish a version

For later versions, update `package.json` and `package-lock.json` together
and merge the version change. From the latest merged `master` on a clean
checkout, tag and push the matching version. For the first release:

```sh
git pull --ff-only origin master
git tag -a v0.1.0 -m "Egglog VS Code extension 0.1.0"
git push origin v0.1.0
```

The release workflow checks the tag against `package.json` and runs the
same Rust, grammar, Node binding, and VSIX checks as PR CI. It publishes
the same verified VSIX to [GitHub Releases](https://github.com/egraphs-good/egglog-language-server/releases),
the VS Code Marketplace, and Open VSX when configured. If a publishing
job fails after another succeeds, fix the reported problem and rerun
failed jobs for the same tag.
