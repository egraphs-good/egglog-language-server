# Releasing Egglog for VS Code

The extension ID is `egraphs-good.egglog-language`. The first release is
`0.1.0`.

## One-time setup

1. Create the `egraphs-good` publisher in the [Visual Studio Marketplace publisher portal](https://marketplace.visualstudio.com/manage)
   if needed, and ensure the account that will publish has access to it.
2. Create an Azure DevOps personal access token for **All accessible organizations**
   with **Marketplace > Manage**. Add it as the repository's
   `VSCE_PAT` [GitHub Actions secret](https://github.com/egraphs-good/egglog-language-server/settings/secrets/actions).
   See the [VS Code publishing guide](https://code.visualstudio.com/api/working-with-extensions/publishing-extension).
3. For Open VSX, set up the `egraphs-good` namespace and a publishing token
   using the [Open VSX publishing guide](https://github.com/eclipse-openvsx/openvsx/wiki/Publishing-Extensions).
   Add that token as `OVSX_PAT` in the same repository settings. Without it,
   the workflow skips Open VSX.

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
