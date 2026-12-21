#!/usr/bin/env bash
# Writes android/keystore.properties and the key from the CI variables. Without them there is no
# build: an app signed with another key does not install over the one people have.
set -euo pipefail
cd "$(dirname "$0")/../../android"

for name in ANDROID_KEYSTORE_B64 ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_ALIAS ANDROID_KEY_PASSWORD; do
  [[ -n "${!name:-}" ]] || { echo "The CI variable $name is not set (see .gitlab-ci.yml)" >&2; exit 1; }
done
umask 077
base64 -d <<<"$ANDROID_KEYSTORE_B64" >ci.jks
# Java reads a backslash in the file as an escape.
printf '%s\n' "storeFile=ci.jks" "storePassword=${ANDROID_KEYSTORE_PASSWORD//\\/\\\\}" "keyAlias=$ANDROID_KEY_ALIAS" \
  "keyPassword=${ANDROID_KEY_PASSWORD//\\/\\\\}" >keystore.properties
