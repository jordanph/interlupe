#!/usr/bin/env bash
set -euo pipefail
[[ $# == 2 && $1 =~ ^[0-9a-f]{64}$ ]]
cd "$2"
printf '%s  manifest.json\n' "$1" | sha256sum -c -
version=$(jq -er .version manifest.json)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $version == "${PWD##*/}" ]]
[[ $R2_ACCOUNT_ID =~ ^[0-9a-f]{32}$ && -n $R2_BUCKET ]]
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
umask 077
printf '%s\n' "$IMAGE_SIGNING_KEY" > "$tmp/key"
unset IMAGE_SIGNING_KEY
openssl pkey -in "$tmp/key" -pubout -outform DER -out "$tmp/pub"
[[ $(tail -c 32 "$tmp/pub" | xxd -p -c 32) == "$VIDEO_SYNC_IMAGE_PUBLIC_KEY" ]]
openssl pkeyutl -sign -rawin -inkey "$tmp/key" -in manifest.json -out "$tmp/signature"
jq -n --rawfile manifest manifest.json --arg signature "$(xxd -p -c 64 "$tmp/signature")" \
    '{manifest: $manifest, signature: $signature}' > "$tmp/stable.json"

r2() {
    aws --region auto --endpoint-url "https://$R2_ACCOUNT_ID.r2.cloudflarestorage.com" \
        s3api "$@" --bucket "$R2_BUCKET"
}
# Never promote an older version. Fail closed on a permissions or connectivity error.
count=$(r2 list-objects-v2 --prefix images/stable.json --query 'length(Contents || `[]`)' --output text)
if [[ $count == 0 ]]; then
    condition=(--if-none-match '*')
else
    etag=$(r2 get-object --key images/stable.json --query ETag --output text "$tmp/current")
    old=$(jq -er '.manifest | fromjson | .version' "$tmp/current")
    [[ $version != "$old" && $(printf '%s\n' "$old" "$version" | sort -V | tail -1) == "$version" ]]
    condition=(--if-match "$etag")
fi

for board in zero2w pi4; do
    file="$board.img.gz"
    key="images/$version/$file"
    hash=$(jq -er --arg b "$board" '.boards[$b].download_sha256' manifest.json)
    [[ $hash =~ ^[0-9a-f]{64}$ ]]
    printf '%s  %s\n' "$hash" "$file" | sha256sum -c -
    # A retry can reuse an identical object after an interrupted promotion.
    if ! r2 put-object --key "$key" --body "$file" --if-none-match '*' \
        --content-type application/gzip --cache-control 'public,max-age=31536000,immutable'; then
        echo "Checking for an identical existing object" >&2
    fi
    r2 get-object --key "$key" "$tmp/$file"
    cmp "$file" "$tmp/$file"
done
r2 put-object --key images/stable.json --body "$tmp/stable.json" "${condition[@]}" \
    --content-type application/json --cache-control 'public,max-age=60'
