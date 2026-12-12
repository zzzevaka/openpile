# Sourced by the build scripts: chooses who signs the app.
# APPLE_SIGNING_IDENTITY if set, else the Apple Development certificate in the
# keychain (macOS then keeps the granted permissions between builds), else "-":
# an ad-hoc signature, as on GitHub.
if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Apple Development: .*\)"/\1/p' | head -1)"
fi
export APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"
