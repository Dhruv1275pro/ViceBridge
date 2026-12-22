# Security Policy

## Supported versions

ViceBridge is developed on the `macos-port` branch. Security fixes are made
there and in the latest tagged release.

| Version | Supported |
| --- | --- |
| `macos-port` (latest commit) | Yes |
| Latest release tag | Yes |
| Older releases and branches | No |

## Reporting a vulnerability

Please do **not** open a public issue for a security problem.

1. Open the repository's **Security** tab and choose **Report a vulnerability**.
   This creates a private advisory visible only to the maintainers.
2. If private reporting is unavailable, contact the repository owner,
   **@Dhruv1275pro**, privately on GitHub.

Please include:

* What the problem is and where it lives (file, command, or feature).
* Steps to reproduce, or a small proof of concept.
* The commit or release you tested.
* Your OS, GPU and driver, and whether you use Wine, Proton, or D3DMetal.
* Relevant logs, with personal paths and game files removed.

Never attach game files, copyrighted assets, proprietary DLLs, or personal
data.

## Scope

In scope:

* The ViceBridge/larp host, layer, launcher scripts, and build/release tooling
  in this repository.
* Memory-safety, privilege, path-handling, update, and supply-chain issues in
  that code.

Out of scope:

* The game itself, its files, or third-party DLLs and services.
* Piracy, repacks, or anything that requires copyrighted game content.
* Problems that only affect an unsupported branch or a modified build.

## What to expect

We will acknowledge a report as soon as we can, investigate it privately, and
tell you whether it is accepted and when a fix is planned. Please give us a
reasonable chance to fix the problem before disclosing it publicly. Good-faith
research that follows this policy is welcome.
