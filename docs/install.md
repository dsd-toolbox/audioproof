[dsd-measure](../README.md) › [Documentation](README.md) › Install

# Install

dsd-measure is a Python package with a command line tool. It needs Python 3.11 or later and a C compiler, because the reference modulator's inner loop is a small C file built the first time it is used.

## Linux

<!-- docs-run: packages=sudo timeout=1500 -->
```sh
sudo dnf install -y gcc git python3-pip pipx
# facts:install kind=pipx-git repo=dsd-toolbox/dsd-measure
pipx install git+https://github.com/dsd-toolbox/dsd-measure@v0.1.3
# /facts
dsd-measure --version
```

On Debian or Ubuntu use `sudo apt install -y build-essential git python3-pip pipx`. To work on the code, clone the repository and run `python3 -m venv .venv && .venv/bin/pip install -e '.[dev]'`.

### Prebuilt wheels (Linux)

A platform wheel for Linux x86-64 or aarch64 (`dsd_measure-VERSION-py3-none-manylinux_2_28_x86_64.whl`, or `..._aarch64.whl`) carries the C core already compiled, so no compiler is needed. It works with every Python 3.11 or later. The core is built with the same flags as the first-use build and the same source, so the bits are identical; its file name holds a hash of the source and flags, and a core with another name is ignored and compiled again. Install with `pip install` on the wheel file. Without a wheel for your system, nothing changes: the core is built the first time it is used.

A maintainer builds the wheels with `scripts/build-wheel.sh` in a `manylinux_2_28` container, and `scripts/check-wheel.sh` installs one without a compiler and checks it; the `wheels` workflow does both.

### Prebuilt wheels (macOS and Windows)

`scripts/build-wheel.sh` also builds a macOS wheel (`macosx_11_0_arm64` or `macosx_10_13_x86_64`, by the Mac it runs on) and a Windows x64 wheel (`win_amd64`, in Git Bash with a MinGW-w64 `gcc`), and `scripts/check-wheel.sh` checks them the same way. The `wheels` workflow runs the Windows job by hand on demand; the public `wheels-macos` workflow builds and checks the macOS arm64 and x86-64 wheels on hosted runners, on a release tag and by hand, and keeps them as job artifacts. They are not yet published.

### macOS installer package

`packaging/macos/build-pkg.sh` builds an installer package for the Mac it runs on (`dsd-measure-VERSION-macos-arm64.pkg` or `-x86-64.pkg`) around the macOS wheel. It carries a Python 3.13 and the locked dependencies, so no compiler, Homebrew or Python is needed for dsd-measure itself; it installs under `/usr/local/lib/dsd-measure`, puts a `dsd-measure` command in `/usr/local/bin` and adds `dsd-measure.app` to Applications, which opens the browser UI. It is built by the public `installer-macos` workflow on the hosted runners, on a release tag and by hand. The package is not signed or notarised until a signing identity exists, so macOS asks you to confirm the first open (Control-click, Open); the SHA-256 of each file is published with it (`shasum -a 256 -c` on the `.sha256` file). The converter (ffmpeg) is still installed separately.

### Windows setup program

`packaging/windows/build-installer.sh` builds a per-user Windows setup program (`dsd-measure-VERSION-windows-x64-setup.exe`, no administrator rights) around the Windows wheel. It carries an embedded Python 3.13 and the locked dependencies, so nothing else needs to be installed; it adds a Start menu entry for the browser UI and, if you tick the box, puts `dsd-measure` on your PATH (uninstalling removes it from your PATH if the installer added it). It is built with Inno Setup 6 by the `installer-windows` workflow (run by hand; it uploads the setup program and its `.sha256` as an artifact). The setup program is not signed until a signing certificate exists, and it is not yet published; the SHA-256 of each file is published with it (`sha256sum -c` on the `.sha256` file, or `Get-FileHash` in PowerShell).

## macOS

These steps are for a Mac with Apple Silicon (M1 or later). Open the Terminal app (press Command and Space, type Terminal, press Return). Step 1 installs [Homebrew](https://brew.sh); it asks for your Mac password, may offer to install the Xcode command line tools (click Install; they provide git and the C compiler), and may take several minutes.

<!-- docs-run: skip="macOS commands; run on macOS by the release test plan (docs/release-test-plan.md), not in the Linux container" -->
```sh
curl -fsSL -o install-homebrew.sh https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh
/bin/bash install-homebrew.sh
```

Step 2 tells Terminal where Homebrew is, then installs ffmpeg and pipx:

<!-- docs-run: skip="macOS commands; run on macOS by the release test plan (docs/release-test-plan.md), not in the Linux container" -->
```sh
/opt/homebrew/bin/brew shellenv >> ~/.zprofile
source ~/.zprofile
brew install ffmpeg pipx
pipx ensurepath
```

Close the Terminal window and open a new one. Step 3 installs dsd-measure, runs the quick check and opens its report:

<!-- docs-run: skip="macOS commands; run on macOS by the release test plan (docs/release-test-plan.md), not in the Linux container" -->
```sh
# facts:install kind=pipx-git repo=dsd-toolbox/dsd-measure
pipx install git+https://github.com/dsd-toolbox/dsd-measure@v0.1.3
# /facts
dsd-measure --version
dsd-measure quick ffmpeg
open report/ffmpeg/index.html
```

## Windows

dsd-measure does not have a published native Windows release yet; use WSL (the Windows Subsystem for Linux) with Ubuntu. (A native Windows x64 setup program exists in the repository; see [Windows setup program](#windows-setup-program).) This is written for Windows 11.

Step 1: open the Start menu, type PowerShell, right-click Windows PowerShell, choose Run as administrator, and run:

<!-- docs-run: skip="Windows PowerShell command, run on Windows by the release test plan (docs/release-test-plan.md), not in the Linux container" -->
```powershell
wsl --install -d Ubuntu
```

Restart Windows when it asks. (This first step was not tested as written; the steps after it were, in WSL2 on Windows 11.) After the restart an Ubuntu window opens (or open Ubuntu from the Start menu); it asks you to choose a user name and a password for Linux. Step 2, in the Ubuntu window:

<!-- docs-run: skip="WSL commands; the Ubuntu packages and pipx steps are run on Ubuntu by the release test plan (docs/release-test-plan.md), not in the Fedora container" -->
```sh
sudo apt update
sudo apt install -y build-essential git python3-pip pipx ffmpeg
pipx ensurepath
```

Close the Ubuntu window and open Ubuntu again. Step 3, install dsd-measure, run the quick check and open the report folder in File Explorer (double-click `index.html` there):

<!-- docs-run: skip="WSL commands; run in Ubuntu by the release test plan (docs/release-test-plan.md), not in the Fedora container" -->
```sh
# facts:install kind=pipx-git repo=dsd-toolbox/dsd-measure
pipx install git+https://github.com/dsd-toolbox/dsd-measure@v0.1.3
# /facts
dsd-measure --version
dsd-measure quick ffmpeg
cd report/ffmpeg
explorer.exe .
```

## Optional tools

dsd-measure can measure other converters as black boxes. [Reference tools](reference-tools.md) describes pinned containers for SoX-DSD, sacd_extract and FFmpeg, run with Podman. None is needed for the reference chain.

## Install with checked dependencies

For measurements you will publish or compare, install NumPy, SciPy and matplotlib exactly as locked, each file checked by its SHA-256, so that the test signals are the same on every machine with the same versions. Unpack the release source, then:

<!-- docs-run: skip="needs the unpacked release source and downloads the locked wheels; run by the release test plan (docs/release-test-plan.md)" -->
```sh
python3 -m venv ~/dsd-measure-venv
~/dsd-measure-venv/bin/pip install --require-hashes -r requirements.lock
~/dsd-measure-venv/bin/pip install --no-deps .
~/dsd-measure-venv/bin/dsd-measure --version
```

The first command line fails, and installs nothing from that file, if any downloaded wheel does not match the hash in `requirements.lock`. A plain `pip install .` or `pipx install` gets the same NumPy and SciPy versions (they are named exactly in `pyproject.toml`) but does not check hashes. Reports record the versions and whether they are the locked ones. See [Reproduce a number](reproduce.md).

## See also

- [User guide](user-guide.md)
- [Command line options](options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
