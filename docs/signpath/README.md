# Code signing with SignPath

ClueHost releases are built unsigned until SignPath is set up. The release workflow
([`.github/workflows/release.yml`](../../.github/workflows/release.yml)) has a **Sign the
installer** job that runs only when the repository variable `SIGNPATH_ORGANIZATION_ID` is set;
without it the draft release ships the unsigned installer and its notes say so.

The configuration inherited from Vibepollo pointed at Nonary's SignPath organization and project
and does not work for this fork. Everything here is for ClueHost's own SignPath project.

## What the job does

1. `ci-windows.yml` uploads `ClueHostSetup-<version>.exe` on its own (not zipped) as a GitHub
   artifact.
2. The job submits that artifact to SignPath through its GitHub connector
   ([`.github/actions/signpath-submit-and-wait`](../../.github/actions/signpath-submit-and-wait/action.yml)),
   so SignPath checks the file was built by this repository's workflow on a GitHub-hosted runner
   ([`.signpath/policies/ClueHost/release-signing.yml`](../../.signpath/policies/ClueHost/release-signing.yml)).
3. It waits for the request to be approved and signed (up to 5 h 45 min), downloads the signed
   EXE, and the draft release uses it; `SHA256SUMS.txt` is computed after signing.

Only the outer EXE is signed: the files inside it (the host, the app, the tools) stay unsigned.
Signing them too needs a hook in `packaging/windows/clue-setup/build.ps1` between staging and
packing, and a second SignPath request.

## Set it up

1. Apply to the [SignPath Foundation](https://signpath.org) open-source program for
   `DanielD2G/ClueHost` (free for OSS; they issue the certificate in their name and review the
   project). Alternatively, buy a SignPath plan with your own certificate.
2. In SignPath, create:
   - project **ClueHost** linked to the GitHub repository, with the GitHub trusted build system;
   - signing policy **release-signing** (manual approval is fine);
   - artifact configuration **cluehost-setup** with the content of
     [`cluehost-setup.artifact-config.xml`](cluehost-setup.artifact-config.xml);
   - an API token for a CI user that can submit to that policy.
3. In GitHub, **Settings → Secrets and variables → Actions**:

   | Kind | Name | Value |
   |---|---|---|
   | Secret | `SIGNPATH_API_TOKEN` | the CI user's API token |
   | Variable | `SIGNPATH_ORGANIZATION_ID` | your SignPath organization ID |
   | Variable (optional) | `SIGNPATH_PROJECT_SLUG` | if not `ClueHost` |
   | Variable (optional) | `SIGNPATH_SIGNING_POLICY_SLUG` | if not `release-signing` |
   | Variable (optional) | `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | if not `cluehost-setup` |

4. Rerun a release (a release candidate is a good test) and approve the request in SignPath.

No certificate or key is ever stored in this repository or in GitHub.
