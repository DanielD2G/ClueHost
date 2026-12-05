# Signing ClueHost with SignPath Foundation: study

Status as of December 4, 2026. This is a study only: it changes no code or CI, and no application was sent.

## The short answer

**We cannot apply yet. We can probably apply after the first release, with one open condition about the drivers.**

- **What holds us back today:** SignPath Foundation requires the project to already be released in the form that is to be signed, and for executables it requires a verifiable reputation. ClueHost was created on December 2, 2026 and has no release. We apply after publishing `0.1.0` (with the self-signed signature) and gathering some visible usage.
- **The open condition:** the terms forbid signing other projects' binaries with our account. The `.cat` catalog of the VHF gamepad and the one of the virtual display are produced by another project (`Nonary/libvirtualgamepad` and `libvirtualdisplay`). Vibepollo can sign them because Nonary maintains all three repos. We do not. There are two ways out: **ask SignPath in writing** in the application, or **build the driver package from source in our CI**, so that the catalog is an artifact of ours. Until that is resolved, the installer and our binaries can be signed with SignPath, and the drivers stay on ClueHost's self-signed certificate.
- **If it is resolved**, the SignPath Foundation signature is enough to install the gamepad on a clean PC without touching `Root`: it is a UMDF (user-mode) driver, so it does not need a Microsoft signature, and adding the publisher's certificate to `TrustedPublisher` is enough. That is what Vibepollo does today.

## 1. SignPath Foundation requirements

Main source: the terms, <https://signpath.org/terms>. The form is at <https://signpath.org/apply>.

| Requirement | What it says | ClueHost today |
| --- | --- | --- |
| License | An OSI-approved open source license, with no commercial dual licensing, for every component. | ✅ GPL-3.0. The VHF driver is MIT. |
| No proprietary parts | The project cannot have proprietary components. | ⚠️ What gets packaged needs checking. `nvngx_truehdr.dll` (NVIDIA runtime) is proprietary. The `build.ps1` in #6 does not ask for it, but does not exclude it either: it has to be confirmed in a real payload before applying. |
| Already released | The project "must already be released in the form that should be signed". | ❌ There is no release. Met with `0.1.0`. |
| Reputation | For executables they ask for "a certain verifiable reputation". The form asks for links showing that the project is used or trusted (press, downloads, GitHub statistics). They publish no numbers. | ❌ 2-day-old repo, no downloads. The decision is at the foundation's discretion. |
| Maintenance | Actively maintained project. | ✅ |
| Who applies | The signing team has to develop the project and own the repo. It does not say a single maintainer cannot. | ✅ Daniel owns `DanielD2G/ClueHost`. It is not confirmed that they accept one-person projects, but Vibepollo has one person in every role. |
| Forks | A modified version of another project can be signed if the original publishes signed builds, if the fork is visible (for example the GitHub fork), if the signed branches come from branches the original signs, and if code coming in from the original is reviewed. | ✅ It is a GitHub fork of `Nonary/Vibepollo`, which signs with SignPath Foundation. ⚠️ `master` has already diverged quite a bit from the original; it is worth explaining in the application. |
| Third-party binaries | Only what is built from your own code is signed. Other projects' binaries are not signed with our account, but they can ship unsigned inside a signed installer. | ⚠️ The gamepad's `.cat` and the virtual display's (see section 2). |
| Exclusions | Malware or unwanted software, tools that exploit or bypass security, system changes without notice, installers without an uninstaller, data collection without a privacy policy. | ✅ The installer states what it installs (service, drivers, firewall) and has an uninstaller. |
| Published signing policy | A "Code signing policy" section or link on the home page and the downloads page, with the credit sentence, the roles and privacy. | ❌ Missing. There is a draft in appendix A. |
| Roles | Authors, reviewers (every change from a non-committer is reviewed) and approvers (each signing request is approved by someone trusted). | ✅ Daniel in all three roles, like Nonary in Vibepollo. |
| MFA | The whole team uses two-factor authentication in SignPath and in the repo. | ❓ Daniel to confirm. |
| Metadata | The product name of the signed binaries has to match the project name, and the version has to be the same across the whole build. | ❌ The C++ binaries say `ProductName = Vibepollo` (`project(Vibepollo ...)` in `CMakeLists.txt`, used by `src/platform/windows/windows.rc`). The Rust binaries have no version resource. It has to be fixed before the first signing request. |

The foundation reviews the project's reputation and control only once, at the start. It can suspend the account without notice and revoke the certificate if the terms are broken (<https://signpath.org/terms>).

## 2. How Vibepollo does it, and what changes for a fork

ClueHost inherited all of Vibepollo's integration. It is in the repo, although our CI does not use it:

- [`docs/signpath/README.md`](../signpath/README.md) explains the flow.
- [`docs/signpath/msi-file-apollo.artifact-config.xml`](../signpath/msi-file-apollo.artifact-config.xml) and [`setup-exe.artifact-config.xml`](../signpath/setup-exe.artifact-config.xml) are copies of the portal configurations.
- [`.github/actions/signpath-submit-and-wait/action.yml`](../../.github/actions/signpath-submit-and-wait/action.yml) submits the request with `signpath/github-action-submit-signing-request` v2 and waits for the result.
- [`.github/workflows/sign-release.yml`](../../.github/workflows/sign-release.yml) and [`ci-windows.yml`](../../.github/workflows/ci-windows.yml) build the release.

The README in `docs/signpath/` says at the top "Historical… SignPath publication is disabled". That notice went in on September 29, 2026 (commit `12e939847`), but it does not reflect what happens in the original: `sign-release.yml` passes `require_signpath_signing: true` with the `release-signing` policy, and in `Nonary/Vibepollo` it ran successfully on November 19, 2026 for stable release 2.18.9 (`gh run list --workflow sign-release.yml`). The nightlies do not use SignPath: they sign the gamepad with a self-signed certificate (`docs/daily-prereleases.md`). Vibepollo's README still has its "Code signing policy" with SignPath.

**Vibepollo's flow:**

1. A job downloads, once, the pinned release of `libvirtualgamepad`, which comes **unsigned on purpose**. Its release says: "Unsigned Windows x64 producer package for downstream SignPath signing". It verifies the tag, the four files, the hashes, the `release-lock.json`, and that the `.cat`, the DLL and the setup tool are unsigned.
2. The build assembles the unsigned MSI and uploads it as a GitHub Actions artifact.
3. **Request 1, `msi-file-apollo`:** inside the MSI, SignPath signs every own binary, the virtual display's `.cat`, the gamepad's `.cat` and `VibeshineVhfGamepadDeviceSetup.exe`, and then the MSI. It **does not sign** the driver DLLs, because the catalog holds their hash and signing them would break installation. It does not sign other parties' binaries either (`nefconc.exe`, SudoVDA, `nvngx_truehdr.dll`).
4. The bootstrapper is rebuilt with the signed MSI inside. **Request 2, `setup-exe`:** SignPath signs the outer `.exe`.
5. Each request waits for a manual approval in the portal. The MSI is approved first.
6. A CI step verifies the signatures, that the gamepad DLL is unchanged, and that the catalog validates.
7. On the PC, the gamepad's `install.ps1` requires the `.cat` and the setup tool to be signed by the same certificate, with subject `SignPath Foundation`, and only then adds that exact certificate to `LocalMachine\TrustedPublisher` and calls `pnputil`. It does not touch `Root`.

The package manifest declares it with `signing.channel = "msi-request-signing"`. This is what the task called the "gamepad release-lock".

**What changes for ClueHost:**

- **Our own project:** yes, the forks rule lets us have our own project in SignPath Foundation. It would be a different organization and a different project, with its own application. Nothing is inherited from Vibepollo's account.
- **The gamepad and the virtual display:** the weak point. Vibepollo signs those catalogs because they belong to the same owner, so they count as "its own code". For us they belong to another project, and the terms say other parties' binaries "must not be signed using your subscription". The producer publishes them unsigned precisely so that whoever packages them signs them, but that does not change SignPath's terms. The ways out, in order of preference:
  1. **Ask in the application** whether we can sign the catalog of a third-party MIT driver that the producer publishes unsigned so the packager signs it (the text is in appendix B). If they say yes, we follow the same flow as Vibepollo.
  2. **Build the driver in our CI:** a fork of `libvirtualgamepad` as a submodule, built with the WDK on a GitHub runner, with the catalog generated by `Inf2Cat`. The catalog becomes a built artifact of code we maintain. Maintaining that build has a cost. `libvirtualdisplay` is already a submodule of this repo.
  3. **Leave the drivers on ClueHost's self-signed certificate** and sign only the installer and our binaries with SignPath.
- **The virtual display:** today it comes signed by its producer with a self-signed certificate, "Sunshine Virtual Display Release Signing". Re-signing that catalog runs into the same rule. If it is left as is, its certificate keeps going into `Root`.

## 3. What can be signed, and the driver on a clean PC

| File | Can it be signed? | Notes |
| --- | --- | --- |
| `ClueHostSetup-<ver>.exe` | ✅ | `<pe-file>`, in a separate request, after building it with the signed payload. |
| Own binaries (`sunshine.exe`, `cluehost-app.exe`, `cluehostctl.exe`, `sunshinesvc.exe`, `sunshine_wgc_capture.exe`, `uninstall.exe`, `zlib1.dll`) | ✅ | Inside `payload.zip`, with `<zip-file>` and one `<pe-file>` per binary. SignPath goes into ZIP and MSI, but not into resources compiled inside an exe (<https://docs.signpath.io/artifact-configuration/reference>). |
| A driver's `.cat` | ✅ technically, with `<catalog-file>` | ⚠️ Subject to the third-party rule (section 2). |
| A driver DLL hashed by the catalog | ❌ Must not be signed | It would change the hash and the driver would not install. |
| Vulkan HDR layer | ⚠️ It depends | The x86 one is built in our build from the `libvirtualdisplay` submodule; the x64 one comes from the producer's release, so it falls under the third-party rule. |
| Other projects' binaries | ❌ Not with our account | They can ship unsigned inside the signed installer. |

**Does it install on a clean PC with only `TrustedPublisher`?** Yes, for this driver:

- **The driver type:** the pinned package (beta.10) is **UMDF only**, a user-mode driver. This is in [`packaging/windows/driver_install_safety.md`](../../packaging/windows/driver_install_safety.md) and in `docs/signpath/README.md`, section "UMDF mouse input". It uses `vhf.sys`, which is a Microsoft kernel driver that already ships with Windows and is signed by Microsoft (<https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/virtual-hid-framework--vhf->).
- **The Microsoft signature:** the Microsoft signing requirement (attestation or WHQL since Windows 10 1607 with Secure Boot) is for **kernel** drivers (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/kernel-mode-code-signing-policy--windows-vista-and-later->). To install the package, the catalog has to be signed by WHQL or by a certificate from a trusted CA (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/pnp-device-installation-signing-requirements--windows-vista-and-later->). The SignPath Foundation certificate meets that.
- **The installation prompt:** Windows installs without a prompt if the publisher is in the machine's `TrustedPublisher` (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/signature-categories-and-driver-installation>, <https://learn.microsoft.com/en-us/windows-hardware/drivers/install/trusted-publishers-certificate-store>). Since the chain already ends at a root Windows knows, there is no need to touch `Root`.
  - No document states this combination in so many words. It is an inference from those two documents, and it is what Vibepollo does in production.
  - I did not test it in a VM.
- **Exceptions:** Windows in S mode requires WHQL catalogs, so it does not install there.
- **If the package changes:** if a future `libvirtualgamepad` release brings back its own `.sys` (`driver/mouse_mapper` exists in the source), that file would need a Microsoft signature through Partner Center, which requires an EV certificate in the publisher's name. SignPath Foundation does not work for that.

**Two warnings from Microsoft's documents:**

- Microsoft recommends adding certificates to `TrustedPublisher` only on internal systems, not in distributed packages. Vibepollo does it anyway.
- The certificate belongs to "SignPath Foundation" and is shared by all its projects. Adding it to `TrustedPublisher` makes Windows install without asking any driver signed by any of the foundation's projects. ClueHost's self-signed certificate in `Root` is worse: it authorizes anything signed with that key.

## 4. Pipeline requirements

- **Verifiable build (origin verification):** mandatory for open source. SignPath verifies that the artifact came from our repo, from an allowed branch (for example `master`), and from which commit and which job (<https://docs.signpath.io/origin-verification>). The build scripts and the CI count as code and are reviewed.
- **Runners:** every job leading to the signing request has to run on GitHub-hosted runners (<https://docs.signpath.io/trusted-build-systems/github>). Our `ci-windows.yml` already falls back to `windows-2022` outside `Nonary/Vibepollo`. There is no need to enable `use_self_hosted`.
- **How it is submitted:** `actions/upload-artifact` v4 or newer, and then `signpath/github-action-submit-signing-request` with `github-artifact-id`, `organization-id`, `project-slug`, `signing-policy-slug` and `artifact-configuration-slug`. The token goes in as a secret (`SIGNPATH_API_TOKEN`). The inherited action already does this.
- **Manual approval:** each release needs one manual approval per request. With two requests (payload and setup), that is two approvals in the portal. Vibepollo waits up to 1 hour per request in `sign-release.yml`, and 5 h 45 min in the `ci-windows.yml` flow.
- **Limits:** not published for the open source program. For reference, the paid Starter plan gives 20 release requests and 100 test requests per project per year, with up to 100 files per request (<https://about.signpath.io/product/editions-explained>). I could not confirm whether that applies to the foundation. I found no file size limit.
- **Policies:** `test-signing` uses a test certificate and is useful for building the CI without spending releases; `release-signing` uses the real certificate (<https://docs.signpath.io/signing-code>).

## 5. The application process

- **Form:** <https://signpath.org/apply>. It asks for:
  - the project: name, repo URL, home page, downloads page (it has to mention SignPath Foundation), privacy policy (if data is collected) and Wikipedia (optional);
  - tagline, category, description and reputation;
  - maintainer type and build system;
  - first name, last name and email of the person who will be the SignPath user, company (optional) and how you found them;
  - and accepting the code of conduct, acknowledging that the certificates are issued in SignPath Foundation's name and can be revoked, and data consent.
- **Response time:** not published. I could not confirm it.
- **After approval:** they create the SignPath user. The next steps are not documented on the public pages. From Vibepollo we know that the project, the GitHub build system, the artifact configurations and the policies have to be set up in the portal.
- **What the user sees:** the publisher is **"SignPath Foundation"**, not "ClueHost". SignPath is not a CA and does not issue certificates in the projects' names (<https://signpath.org/terms>). The key stays in SignPath's HSM. I could not confirm whether the certificate is OV or EV, or which CA issues it.
- **SmartScreen:** SignPath publishes nothing about SmartScreen reputation. Since it is a shared certificate, the publisher's reputation is shared. Microsoft says reputation builds over time, per publisher and per hash, and that EV no longer bypasses it (<https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation>).

## 6. If we are not eligible yet

**What is missing and when:**

| Missing | When |
| --- | --- |
| A public release | With `0.1.0`, signed with the self-signed certificate. |
| Reputation | A few weeks later: release downloads, Clue usage, some mention outside GitHub. There is no number. |
| Signing policy in the README | Whenever you want. The text is in appendix A; best published together with the application. |
| `ProductName = ClueHost` in every binary, and a version in the Rust binaries | Before the first signing request, in a code PR. |
| Answer about the third-party catalogs | In the application (appendix B). |

**Alternatives:**

| | SignPath Foundation | Azure Artifact Signing (formerly Trusted Signing) | Purchased certificate |
| --- | --- | --- | --- |
| Cost | Free | Basic USD 9.99 per month, 5,000 signatures; Premium USD 99.99 per month (<https://prices.azure.com/api/retail/prices?$filter=serviceName%20eq%20'Trusted%20Signing'>). Does not accept free or sponsored subscriptions. | Certum Open Source: about EUR 69 with reader and card, only for individuals with a non-commercial open source project (<https://shop.certum.eu/open-source-code-signing.html>). Commercial OV: USD 129 to 220 per year (SSL.com, Sectigo resellers; the price for individuals is not published). |
| Identity | Reviewed by the foundation; the certificate is the foundation's. | Individuals: **United States and Canada only**. Organizations: United States, Canada, EU, United Kingdom and other listed countries. **Argentina is not listed** (<https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart>). | ID document, proof of address and validation. Certum lists no country restriction. |
| Visible publisher | "SignPath Foundation" | The validated name. | Daniel's name (Certum adds "Open Source Developer"). |
| UMDF drivers | Technically yes; the third-party rule is open. | Signs everything SignTool signs, `.cat` included. Certificates last a few days, so pinning the leaf in `TrustedPublisher` does not work. | Yes. The certificate has to be added to `TrustedPublisher` on every renewal. |
| Key | In SignPath's HSM. | Managed by Azure. | In hardware since June 2023: token or cloud HSM (<https://cabforum.org/working-groups/code-signing/requirements/>). Certificates last at most 459 days since 2026. |
| CI | GitHub Actions with origin verification. | Azure action in CI. | A physical token does not work for hosted CI; the provider's cloud signing is needed (extra cost). |

**I could not verify:** SSL.com prices for individuals and their cloud signing (eSigner), Sectigo's direct price, or whether Certum's cloud option (SimplySign) can be used from GitHub Actions without manual intervention.

**Reading:** for someone in Argentina, Azure is ruled out. Between SignPath Foundation (free, with the drivers question) and Certum Open Source (cheap, with Daniel's name, but hard to automate in CI), SignPath is the best option if the drivers question is resolved.

## 7. Migration plan from ClueHost's self-signed certificate

Starting from what comes with `DanielD2G/ClueHost#6`: CI signs the gamepad's `.cat` and setup tool with a self-signed PFX stored as a secret; the installer asks for consent for that thumbprint and adds it to `Root` and `TrustedPublisher`, recording what was there before.

**In CI:**

1. Add the SignPath secrets and variables: `SIGNPATH_API_TOKEN`, the organization ID, the project and the policies.
2. After building the stage, upload `payload.zip` as an artifact. If the drivers are covered, sign in **request 1** (`payload-zip`) the own binaries, plus the gamepad's `.cat` and setup tool.
3. Rebuild `cluehost-setup` with the signed payload and sign the outer `.exe` in **request 2** (`setup-exe`). Both configurations go to the portal, with copies in `docs/signpath/`, replacing Vibepollo's.
4. Reuse `.github/actions/signpath-submit-and-wait` and the signature verification step, changing the expected subject to SignPath Foundation's.
5. Test first with `test-signing`.
6. **Remove:** the `signtool` step with the self-signed PFX. The PFX secrets are deleted only after a release that no longer needs them.

**In the installer:**

1. `drivers\signers.txt` will show `SignPath Foundation` and not self-signed, so the **Virtual gamepad** switch with consent stops being shown.
2. Trust: only the exact leaf certificate in `TrustedPublisher`, nothing in `Root`. The VHF package's `install.ps1` already accepts that path (it requires the `SignPath Foundation` subject on both files), so it does not need patching. The self-signed certificate does need the patch, because the script only accepts consent for the Nonary Nightly thumbprint (`docs/clue/installer.md` in #6).
3. **Cleanup:** on an update, remove ClueHost's self-signed certificate from `Root` and `TrustedPublisher` wherever our installation added it. The `HKLM\SOFTWARE\ClueHost\Certificates` record already exists so that what was there before is not touched.
4. The SignPath Foundation certificate in `TrustedPublisher` may have been put there by Vibepollo. On uninstall, the same record is honored and it is not removed if it was already there.
5. **Remove:** `--trust-gamepad-certificate` and the trust screen. Best to keep them accepted with no effect for one release, so as not to break scripts.

**If SignPath does not allow signing the third-party catalogs:** the installer and the binaries are signed with SignPath and the drivers stay as today, with ClueHost's self-signed certificate and the virtual display's. SmartScreen improves, but the gamepad consent stays.

## 8. Risks

- **Rejection for reputation:** the most likely risk at the start, and the foundation gives no numbers. Mitigation: apply after `0.1.0`, with download data.
- **The third-party catalogs:** if they are signed without permission, the foundation can revoke the certificate, even retroactively, and that would affect every user. Do not sign the catalogs without a written answer.
- **Shared certificate:** if another project signs malware, the publisher's reputation can drop for everyone. And `TrustedPublisher` lets any of the foundation's projects' drivers install without a prompt.
- **The publisher does not say "ClueHost":** in the UAC prompt and in the file properties, the user sees "SignPath Foundation".
- **Manual approval:** each release waits for Daniel to approve in the portal, and if nobody approves, the job times out. The order matters: first the payload, then the setup.
- **Metadata:** a binary that says `Vibepollo`, or with different versions, makes the request fail.
- **Future kernel drivers:** if the gamepad package brings back a `.sys`, neither SignPath nor an OV certificate is enough; Partner Center with EV is needed.
- **The terms change:** part of the terms is marked as a draft, and the foundation can require new practices, such as an SBOM.

## Appendix A. Draft signing policy for the README

It goes in `README.md` (its own section, linked from the downloads or release page). The credit sentence and the three elements are the ones the terms require.

```markdown
### Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

ClueHost is a fork of [Vibepollo](https://github.com/Nonary/Vibepollo). Only binaries built from this repository by GitHub Actions are signed.
Third-party components shipped in the installer keep their publishers' signatures and are not re-signed.

- **Committers and reviewers:** [DanielD2G](https://github.com/DanielD2G)
- **Approvers:** [DanielD2G](https://github.com/DanielD2G)

Every change from outside contributors is reviewed before merging, and every release signing request is approved by hand.

**Privacy:** ClueHost will not transfer any information to other networked systems unless specifically requested by the user or the operator,
such as streaming to a paired Clue device. It sends no telemetry.
SignPath receives only the build artifacts and the GitHub build metadata it needs to sign a release.
```

Before publishing it, Daniel confirms the privacy sentence: that the host does nothing on the network on its own (for example, checking for updates).

## Appendix B. Answers for the form

The fields marked **[PENDING: Daniel]** are the ones only he knows or decides. Nothing was sent.

| Field | Proposed answer |
| --- | --- |
| Project Name | ClueHost |
| Repository URL | https://github.com/DanielD2G/ClueHost |
| Homepage URL | https://github.com/DanielD2G/ClueHost **[PENDING: Daniel, if there is a site]** |
| Download URL | https://github.com/DanielD2G/ClueHost/releases (the page has to mention SignPath Foundation) |
| Privacy Policy URL | The link to the README's "Code signing policy" section (we collect no data) |
| Wikipedia URL | (empty) |
| Tagline | Windows game streaming host for the Clue Android client. |
| Category | **[PENDING: Daniel]** (the closest option in the list, for example Games or Utilities) |
| Description | ClueHost is a GPL-3.0 game streaming host for Windows. It is a GitHub fork of Vibepollo (Apollo/Sunshine), which is signed through SignPath Foundation, and it pairs with the open-source Clue Android client (github.com/DanielD2G/Clue). It installs a service, a desktop app, a virtual display driver and a user-mode (UMDF) virtual gamepad driver. Releases are built on GitHub-hosted runners. |
| Reputation | **[PENDING: Daniel]** Links to the release downloads (`gh api repos/DanielD2G/ClueHost/releases`), GitHub stars and insights, mentions in forums or social media, Clue users. |
| Maintainer Type | **[PENDING: Daniel]** (individual) |
| Build System | GitHub Actions |
| First/Last Name, Email | **[PENDING: Daniel]** |
| Company Name | (empty, or **[PENDING: Daniel]**) |
| Primary Discovery Channel | **[PENDING: Daniel]** (for example "Vibepollo's README") |
| Checkboxes | Daniel accepts them after reading the code of conduct and the terms. |

**The question to SignPath** about the drivers. If the form has no free-text field, it goes at the end of the description or in an email after approval:

> Our installer bundles the virtual gamepad driver from Nonary/libvirtualgamepad (MIT). Its producer publishes the driver package unsigned on purpose, so that downstream packagers sign the catalog, and Vibepollo signs it through its SignPath Foundation project. May ClueHost sign that driver's catalog (.cat) and its device setup tool with its own project, or should we build the driver package from source in our CI first? The same question applies to the virtual display driver catalog from libvirtualdisplay. The driver DLLs themselves would stay unsigned and byte-for-byte unchanged.

## Steps for Daniel

1. Publish `0.1.0` with the self-signed certificate, as decided.
2. Turn on MFA on GitHub, if it is not on, and use it in SignPath too.
3. Decide whether to approve a code PR that sets `ProductName = ClueHost` in every binary and a version in the Rust binaries.
4. Review and publish the appendix A policy in the README.
5. Once there is visible usage, fill in the pending items in appendix B and send the form at <https://signpath.org/apply>, with the question about the drivers.
6. With the answer: if they approve, commission the CI and installer PR from section 7. If the drivers are not covered, decide between building the gamepad in our CI or leaving the drivers on the self-signed certificate.
