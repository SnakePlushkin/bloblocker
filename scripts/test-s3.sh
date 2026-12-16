#!/usr/bin/env bash
set -euo pipefail
# Override BLOB_TEST_S3_IMAGE with a locally available MinIO image to run the same suite there.
image="${BLOB_TEST_S3_IMAGE:-rustfs/rustfs:1.0.7}"
container="blob-s3-test-$$"
port="${BLOB_TEST_S3_PORT:-19291}"
trap 'docker rm -f "$container" >/dev/null 2>&1 || true' EXIT
if [[ "$image" == *minio* ]]; then
  docker run --rm -d --name "$container" -p "127.0.0.1:$port:9000" -e MINIO_ROOT_USER=blobtest -e MINIO_ROOT_PASSWORD=blobtest-secret-key "$image" server /data >/dev/null
else
  docker run --rm -d --name "$container" -p "127.0.0.1:$port:9000" -e RUSTFS_ACCESS_KEY=blobtest -e RUSTFS_SECRET_KEY=blobtest-secret-key -e RUSTFS_CONSOLE_ENABLE=false "$image" /data >/dev/null
fi
export AWS_ACCESS_KEY_ID=blobtest AWS_SECRET_ACCESS_KEY=blobtest-secret-key AWS_DEFAULT_REGION=us-east-1
export AWS_ENDPOINT_URL="http://127.0.0.1:$port" BLOB_TEST_S3_BUCKET=blob-mvp-test
for attempt in $(seq 1 40); do
  if aws --endpoint-url "$AWS_ENDPOINT_URL" s3api create-bucket --bucket "$BLOB_TEST_S3_BUCKET" >/dev/null 2>&1; then break; fi
  sleep 1
done
cargo test -p blob-backend tests::s3 -- --ignored
BLOB_BINARY="${BLOB_BINARY:-$PWD/target/debug/blob}" python3 demo/e2e.py
