# Releasing player software

The Mac app downloads only the boards in the current batch. Each release contains
both boards from one commit. Only generic Buildroot bases belong in the public
bucket. Never upload player exports, Wi-Fi configuration, SSH keys or videos.

## Local packaging

From the repo root, run `make boot-image` and `make boot-image-pi4` using clean
build volumes. Then run the following with a fresh release number.

```sh
python3 tools/package-images.py 0.1.0
cat artifacts/releases/0.1.0/manifest.json
```

The packager checks each disk signature, MBR partition types and provisioning
checksum, then produces two gzip files and a manifest with exact byte lengths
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
4. Build the Mac installer with the same public key and public HTTPS prefix.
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
   builds both targets on separate Linux runners, checks the partitions and
   retains the compressed `candidate` artifact for 30 days. Check available disk
   and build time on the first run. If needed, move the build jobs to larger
   isolated runners.
2. Download the candidate. In its version directory, record
   `shasum -a 256 manifest.json` and compare it with the workflow summary.
   Prepare local bases for the installer using these commands.

   ```sh
   for board in zero2w pi4; do
       gzip -dc "$board.img.gz" > "$board.img"
       jq -r --arg board "$board" '.boards[$board].image_sha256' manifest.json \
           > "$board.img.provisioning.sha256"
   done
   ```

3. Use local images in Output. Check real HDMI playback and power-cycle
   recovery on each board. Test a mixed set on Ethernet and Wi-Fi, start one
   player first and check that the late joiner catches up without restarting
   the incumbent. Check visible sync across a loop. Verify redistribution
   notices and corresponding source availability before public release.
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
