# Releasing Egglog for VS Code

The extension ID is `egraphs-good.egglog`.

## One-time setup

1. In the [Visual Studio Marketplace publisher portal](https://marketplace.visualstudio.com/manage),
   open the `egraphs-good` publisher and create a Trusted Publishing policy.
   Use **GitHub Actions**, repository owner `egraphs-good`, repository
   `egglog-language-server`, and workflow `release.yml`. Leave the environment
   field empty. The workflow obtains a short-lived publishing credential via
   OIDC. See the [VS Code publishing guide](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#publish-with-github-actions-and-trusted-publishing).
2. In [Open VSX Trusted Publishers](https://open-vsx.org/user-settings/trusted-publishers),
   select namespace `egraphs-good` and extension `egglog`. Choose **GitHub Actions**,
   repository owner `egraphs-good`, repository `egglog-language-server`, and workflow
   `release.yml`. Leave the environment field empty. Register this policy before
   pushing the next release tag. The initial Open VSX upload of `0.1.1` already
   satisfies the active-version requirement. See the [Open VSX Trusted Publishing guide](https://github.com/eclipse-openvsx/openvsx/wiki/Trusted-Publishing).

## Publish a version

For later versions, update `package.json` and `package-lock.json` together
and merge the version change. From the latest merged `master` on a clean
checkout, tag and push the matching version. For example, to publish `0.1.2`:

```sh
git pull --ff-only origin master
git tag -a v0.1.2 -m "Egglog VS Code extension 0.1.2"
git push origin v0.1.2
```

The release workflow checks the tag against `package.json` and runs the
same Rust, grammar, Node binding, and VSIX checks as PR CI. It publishes
the same verified VSIX to [GitHub Releases](https://github.com/egraphs-good/egglog-language-server/releases),
the VS Code Marketplace, and Open VSX. The three publishing jobs run
independently. If a publishing job fails, fix the reported problem and
rerun failed jobs for the same tag.
