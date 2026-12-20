# Putting the repository online and publishing the first release

One-time setup, about 10 minutes.

## 1. Create the repository

On GitHub, create a **public**, empty repository named `gpu-game-mode` (no README, no license).

Suggested description:
> Tray app for Windows and Linux that pauses your local AI (Ollama) when a game starts and gives the GPU back when you're done.

Suggested topics: `ollama`, `gaming`, `gpu`, `tauri`, `rust`, `system-tray`, `homelab`.

It must be public: the app downloads its updates without a GitHub account, which a private repository refuses.

## 2. Create the update signing key

It guarantees the app only installs versions you published. Node.js is needed:

```bash
npx @tauri-apps/cli@2 signer generate -w ~/.tauri/gpu-game-mode.key
```

Pick a password (or leave it empty). Two files are created:
- `~/.tauri/gpu-game-mode.key`: the **private** key. Keep it safe (password manager) and never commit it.
  If you lose it, installed copies can no longer update themselves.
- `~/.tauri/gpu-game-mode.key.pub`: the **public** key.

## 3. Store the keys in GitHub

The private key can sign updates that every installed copy accepts, so it lives in an environment that only
version tags can use.

In the repository: **Settings > Environments > New environment**, named `release`. Under "Deployment branches and
tags", pick "Selected branches and tags" and add the **tag** rule `v*`. Then, in that environment, "Add environment
secret":

| Name | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | the whole content of `gpu-game-mode.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the password you chose |

In **Settings > Secrets and variables > Actions**, **Variables** tab, "New repository variable":

| Name | Value |
|---|---|
| `TAURI_UPDATER_PUBKEY` | the whole content of `gpu-game-mode.key.pub` (a single line) |

## 4. Push the code

From the unzipped folder:

```bash
git init -b main
git add .
git commit -m "GPU Game Mode 0.1.0"
git remote add origin git@github.com:YOUR-ACCOUNT/gpu-game-mode.git
git push -u origin main
```

The **CI** workflow runs (format, lint, tests on Windows and Linux).

## 5. Publish the release

```bash
git tag v0.1.0
git push origin v0.1.0
```

The **Release** workflow (about 15 minutes) creates the "GPU Game Mode v0.1.0" release with the installers and
the `latest.json` file. If a key is missing, it stops right away with a clear message.

## 6. Install

Download the installer for your system from the release (see the README). From then on, new versions install
from the app.
