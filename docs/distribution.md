# Distribution checklist

## Source repository

- Decide what reuse to permit for the original project code and artwork.
  There is currently no top-level project licence. Review
  [GitHub's licensing guide](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository)
  before adding one. Third-party components retain their own terms.
- Review the branch and its history before publishing. Author metadata,
  historical hostnames and deployment examples remain in history. Keep
  private keys, credentials, provisioned images, videos and machine logs
  outside Git. Check both tracked files and staged changes.
- Record the release commit, build configuration, dependency versions,
  notices and source locations for each distributed artifact.

## macOS app

- [bundle.sh](../installer/bundle.sh) packages a standalone ffprobe and
  three e2fsprogs tools. Check the shipped app's `Contents/Resources/FFmpeg`
  and `Contents/Resources/E2fsprogs` for the matching source archives,
  build scripts and licence or notice files. Review the
  [FFmpeg licensing guidance](https://ffmpeg.org/legal.html) against the
  actual build flags and e2fsprogs' NOTICE and component licences in its archive.
- Review the Rust dependencies in [installer/Cargo.lock](../installer/Cargo.lock)
  for the shipping target, including GPUI and GPUI Component. Collect required
  licences and attribution for libraries and assets shipped with the app.
  The existing helper archives cover only those tools.
- Test the signed and notarised distribution on a clean Mac. Verify the
  production download URL and public key. Keep signing credentials out of
  the bundle.

## Board images

- For each board, run Buildroot's `make legal-info` in the matching configured
  build tree. Retain the manifests, licence texts, sources and warnings.
  [Buildroot's manual](https://buildroot.org/downloads/manual/manual.html#legal-info)
  explains gaps that require manual review. Check the kernel, external
  toolchain, BusyBox, multimedia libraries, board firmware, Wi-Fi firmware,
  local Rust package and its locked dependencies.
- Check redistribution rights for firmware and proprietary assets. Prepare
  matching source, patches, configuration, build scripts and notices as
  applicable. The [image workflows](image-releases.md) publish the compressed
  images and signed manifest. They do not collect or publish this material.
- Verify the empty data partition on both candidates. Keep provisioned cards
  and hardware diagnostics private.

## Website

Review rights to the images, icons and fonts in the generated site and
attribution for any redistributed components. Publish only
[website/dist](../website/README.md) after a fresh build.
