[audioproof](../README.md) › [Documentation](README.md) › Container image

# Container image

From 0.4.0, each release also has a small container image of the Linux x86-64 program: `ghcr.io/dsd-toolbox/audioproof`.

The release workflow builds it from the release file, with build provenance. It holds the program and its licence texts on a Red Hat micro image, and runs as a user without rights.

<!-- docs-run: skip="needs a published image and a container engine" -->
```sh
podman run --rm ghcr.io/dsd-toolbox/audioproof:0.4.0 --version
podman run --rm -v /srv/audio:/data:ro,z ghcr.io/dsd-toolbox/audioproof:0.4.0 identical /data/original.flac /data/captured.wav
```

`/srv/audio` stands for the folder with your files. The program must be able to read them as user 65534. `z` gives the folder an SELinux label that containers may read; leave it out on a system without SELinux.

- **Output files.** `--rm` deletes everything the program writes inside the container. To keep a file, write it to a mounted folder that user 65534 may write to, without `ro`.
- **Converters and decoders.** `--command` starts a program inside the container, and the image has no converter or decoder. Mount yours, or use the program from the [release page](https://github.com/dsd-toolbox/audioproof/releases) instead.
- **GitHub Actions.** A step on a Linux x86-64 runner runs the same commands with `docker` in place of `podman`.

Check the provenance: `gh attestation verify oci://ghcr.io/dsd-toolbox/audioproof:0.4.0 --repo dsd-toolbox/audioproof`.

## Pin the image

Give the image by its digest, so that a moved tag cannot change your check. For 0.4.0:

<!-- docs-run: skip="needs a published image and a container engine" -->
```sh
podman run --rm ghcr.io/dsd-toolbox/audioproof@sha256:e0826b8405aec2d030671f0bffa7a1e356cf89426aa2c3f0b4df1cd6a21ce81e --version
```

For another version, the job summary of its release run shows the digest, and `podman inspect` prints it after a pull.

## See also

- [Command line options](options.md): every command.
- [Release](../CONTRIBUTING.md#releases): how the image is made and tagged.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
