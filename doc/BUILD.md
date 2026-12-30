# Build

Start by cloning the repository:

```sh
git clone https://github.com/a-crate/ao3-reader.git
cd ao3-reader
```

## Plato

#### Preliminary

Install the required dependencies: `wget`, `curl`, `git`, `pkg-config`, `unzip`, `jq`, `patchelf`, `zip`.

Install the Kobo toolchain (`kobo-toolchain.sh` downloads it into `kobo-build/` and prints the directory to add to `$PATH`; the release workflow does the same):
```sh
export PATH="$(./kobo-toolchain.sh):$PATH"
```

Install *rustup*:
```sh
curl https://sh.rustup.rs -sSf | sh
```

Install a nightly toolchain (the build uses unstable features) and the appropriate target:
```sh
rustup toolchain install nightly
rustup target add --toolchain nightly arm-unknown-linux-gnueabihf
```

The build needs the nightly toolchain, e.g. `export RUSTUP_TOOLCHAIN=nightly`.

### Build Phase

```sh
./build.sh
```

### Distribution

```sh
./dist.sh
./bundle.sh # wraps `dist/` and the NickelMenu menu entry into an installable zip
```

## Release

`.github/workflows/release.yml` cross-compiles the armhf binary with the Kobo toolchain and publishes the installable `ao3reader-<version>.zip` - manually, or whenever a `v*` tag is pushed.

The workflow's steps can be reproduced locally in a container:
```sh
./containers/development.sh build-release
```

## Developer Tools


### Emulator

Install one additional dependency: *SDL2*.

You can then run the emulator with:
```sh
./run-emulator.sh
```

### Importer

You can install the importer with:
```sh
./install-importer.sh
```
