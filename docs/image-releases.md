# Releasing player software

Each release contains one generic Zero 2 W image. Distribute installer 0.2.0
or newer before switching the stable channel. Earlier installers cannot provision four-partition cards. See [network updates](network-updates.md) for signing, activation and recovery.
Only generic Buildroot images belong in the public
bucket. Never upload player exports, Wi-Fi configuration, SSH keys or videos.

## Local packaging

From the repo root, run `VIDEO_SYNC_RELEASE=0.2.0 VIDEO_SYNC_IMAGE_PUBLIC_KEY="$PUBLIC_KEY_HEX" make boot-image` using a clean build volume.
Then run the following with a fresh release number.

```sh
python3 tools/package-images.py 0.2.0
cat artifacts/releases/0.2.0/manifest.json
```

The packager checks the disk signature, MBR partition types and provisioning
checksum, then produces `zero2w.img.gz` and a manifest with exact byte lengths
and SHA-256 digests. A new output directory prevents accidental replacement.
The manifest stays unsigned until promotion. The ignored installer integration
test signs it with an ephemeral test key. See the [test command](../installer/README.md).

## Configure production once

1. Create a dedicated R2 Standard bucket. Attach a [custom download domain](https://developers.cloudflare.com/r2/data-access/public-buckets/)
   with public reads. Keep `images/stable.json` on a short cache lifetime and
   serve `.img.gz` as opaque gzip files without Content-Encoding or transforms.
   Allow byte ranges. Create bucket-scoped Object Read & Write API credentials for
   the [R2 S3 endpoint](https://developers.cloudflare.com/r2/examples/aws/aws-cli/).
2. Generate a dedicated Ed25519 key with OpenSSL 3 outside the repository.
   Keep a secure backup. The second command prints the 64-character public key.

   ```sh
   umask 077
   openssl genpkey -algorithm ED25519 -out image-signing.pem
   openssl pkey -in image-signing.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32
   ```

3. Create a GitHub environment named `image-production`. Restrict deployment to
   protected `main` and configure required reviewers where available. Protect
   the `images-v*` tags and review changes to release scripts and workflows.
   Add secrets `IMAGE_SIGNING_KEY` (entire PEM), `R2_ACCESS_KEY_ID` and
   `R2_SECRET_ACCESS_KEY`. Add variables `R2_BUCKET`, `R2_ACCOUNT_ID` and
   `VIDEO_SYNC_IMAGE_PUBLIC_KEY` (lowercase hex).
4. Also set the repository variable `VIDEO_SYNC_IMAGE_PUBLIC_KEY` for the candidate image workflow. Keep it identical to the production environment public key. Build the Mac installer with the same public key and public HTTPS prefix.
   The private key and R2 credentials never go into the installer.

   ```sh
   VIDEO_SYNC_IMAGE_URL=https://downloads.example.com/images \
   VIDEO_SYNC_IMAGE_PUBLIC_KEY="$PUBLIC_KEY_HEX" ./installer/bundle.sh
   ```

   Replace the example domain and set `PUBLIC_KEY_HEX` first. Without these
   settings, development builds offer local image selection. The bundle script
   signs locally. Handle Developer ID signing and notarization separately for
   public Mac distribution.

## Build, test, then promote

1. Push a stable version tag such as `images-v1.2.0`. **Build player images**
   builds the Zero 2 W image, checks the partitions and
   retains the compressed `candidate` artifact for 30 days. Check available disk
   and build time on the first run. If needed, move the build job to a larger
   isolated runner.
2. Download the candidate. In its version directory, record
   `shasum -a 256 manifest.json` and compare it with the workflow summary.
   Prepare the local base for the installer using these commands.

   ```sh
   gzip -dc zero2w.img.gz > zero2w.img
   jq -r '.boards.zero2w.image_sha256' manifest.json > zero2w.img.provisioning.sha256
   ```

3. Use local images in Output. Check real HDMI playback and power-cycle
   recovery. Test two players on USB Ethernet and Wi-Fi. Start one
   player first and check that the late joiner catches up without restarting
   the incumbent. Check visible sync across a loop. Complete the
   [distribution checklist](distribution.md) before public release.
4. From `main`, run **Promote tested player images** with the successful build
   run ID and the tested manifest SHA-256. The job verifies the digest, signs
   the exact manifest bytes with Ed25519, checks the configured public key,
   uploads immutable objects and compares their readbacks. It publishes
   `images/stable.json` last as a single JSON envelope with the manifest string
   and hex signature. [Conditional writes](https://developers.cloudflare.com/r2/api/s3/api/)
   prevent a concurrent release from replacing an unexpected stable pointer.
5. Test the production bundle on a clean Mac, then offline. Interrupt a
   download, retry and check that previously validated files remain usable.

Use increasing X.Y.Z versions. To revert a faulty release, package the known
good code under a higher version. The client remembers the highest compatible
manifest in its cache and rejects lower versions and changed releases at the
same version. Clearing the entire cache resets that history. A signed manifest
has no expiry, so an offline client cannot establish freshness. Plan signing
key rotation with an installer update before changing the production key.

## Cloudflare preview without a custom domain

Run `./tools/bundle-preview.sh` from the repository root on macOS to rebuild
the local installer with automatic downloads. It uses the public test key
and the [signed test manifest](https://pub-c76323625f0745b4a48f1136e49e8f73.r2.dev/images/stable.json)
in the `multiscreen-test-images` R2 bucket. Opening Output downloads the
Zero 2 W image or reuses the verified cache. Keep the test key and rate-limited
development endpoint separate from production releases.

The [website preview](https://multiscreen-preview-7c42.pages.dev/) is a
public Pages direct upload with indexing discouraged. To refresh it, run
the following from the repository root with an authorised Wrangler session.
The separate staging directory keeps preview indexing rules out of production.
The installer ZIP is larger than a Pages asset. For a new preview app,
package the local build and upload it to R2 first. Use a content-specific
URL so older pages still download their matching installer. For website-only
changes, reuse the existing public INSTALLER_URL and skip the upload.

```sh
npm ci
(cd website && npm ci)
if [ -z "${INSTALLER_URL:-}" ]; then
  (cd website && npm run build) || exit 1
  zip=website/dist/Video-Sync-Installer.zip
  key="installers/$(shasum -a 256 "$zip" | cut -d' ' -f1)/Video-Sync-Installer.zip"
  npx wrangler r2 object put "multiscreen-test-images/$key" --remote --file "$zip" \
    --content-type application/zip --content-disposition attachment || exit 1
  INSTALLER_URL="https://pub-c76323625f0745b4a48f1136e49e8f73.r2.dev/$key"
fi
curl -fsSI "$INSTALLER_URL" || exit 1
(cd website && SITE_URL='' INSTALLER_URL="$INSTALLER_URL" npm run build) || exit 1
preview=$(mktemp -d)
cp website/dist/*.html website/dist/*.webp website/dist/*.png website/dist/*.svg website/dist/*.ffpreset website/dist/styles.css website/dist/currency.js "$preview/"
printf '/*\n  X-Robots-Tag: noindex, nofollow\n' > "$preview/_headers"
printf 'User-agent: *\nDisallow: /\n' > "$preview/robots.txt"
npx wrangler pages deploy "$preview" --project-name multiscreen-preview-7c42
```
