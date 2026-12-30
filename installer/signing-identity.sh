#!/bin/sh
set -eu

if [ -n "${MAC_SIGN_IDENTITY:-}" ]; then
    printf '%s\n' "$MAC_SIGN_IDENTITY"
    exit 0
fi

# Select by certificate fingerprint so a partial name cannot match another team.
identities=$(security find-identity -v -p codesigning)
printf '%s\n' "$identities" | awk '
    /"Developer ID Application: / && length($2) == 40 && $2 ~ /^[[:xdigit:]]+$/ {
        certificates[$2] = 1
    }
    END {
        for (id in certificates) { count++; fingerprint = id }
        if (count != 1) {
            print "Expected one Developer ID Application certificate. Check Keychain or set MAC_SIGN_IDENTITY." > "/dev/stderr"
            exit 1
        }
        print fingerprint
    }
'
