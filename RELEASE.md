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

The release workflow checks the version tag and builds six VSIXs. Five packages
bundle a native server for `darwin-arm64`, `darwin-x64`, `linux-arm64`,
`linux-x64`, and `win32-x64`. The Linux packages are tested against glibc 2.28.
The untargeted package keeps the Rust sources for platforms that build locally.

The workflow sends the same verified VSIXs to
[GitHub Releases](https://github.com/egraphs-good/egglog-language-server/releases),
the VS Code Marketplace, and Open VSX. The registry jobs publish the targeted
packages before the universal source fallback.

The publishing jobs run independently. If a job fails after uploading some
targets, rerun that job for the same workflow run. It skips active versions
already published for a target. For Open VSX, wait for any pending scans to
finish before retrying. If Open VSX rejects a package, address the reported
error. Verify the five targets and the universal package are available from
both registries after the retry.
