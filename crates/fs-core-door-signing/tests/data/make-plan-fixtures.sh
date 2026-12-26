#!/usr/bin/env bash
# Makes the fixtures of the plan rows with the real GnuPG: one made-up key (key-p), two plans and their detached signatures.
# Usage: make-plan-fixtures.sh <scratch folder (not /tmp)> <output folder>. Output: key-p.pub.hex, plan-ok.bin, plan-ok.sig.hex,
# plan-other.bin (a plan of ANOTHER id, validly signed), plan-late.bin (the right id, but not on the first line), their .sig.hex, plan-p.fingerprint.
set -euo pipefail
work=$1; out=$2
rm -rf "$work"; mkdir -p "$work" "$out"; chmod 700 "$work"
export GNUPGHOME=$work
hex() { od -An -v -tx1 | tr -d ' \n'; }
gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key "key-p@example.invalid" ed25519 sign never 2>/dev/null
fp=$(gpg --list-keys --with-colons "key-p@example.invalid" | awk -F: '/^fpr/{print $10; exit}')
printf '%s\n' "${fp,,}" > "$out/plan-p.fingerprint"
gpg --export "$fp" | hex > "$out/key-p.pub.hex"
printf 'plan-id: 00112233445566778899aabbccddeeff\nrpm -U -- /var/cache/freesynergy/example.rpm\n' > "$out/plan-ok.bin"
printf 'plan-id: ffeeddccbbaa99887766554433221100\nrpm -U -- /var/cache/freesynergy/example.rpm\n' > "$out/plan-other.bin"
printf 'comment\nplan-id: 00112233445566778899aabbccddeeff\nrpm -U -- /var/cache/freesynergy/example.rpm\n' > "$out/plan-late.bin"
for n in ok other late; do
  gpg --batch --pinentry-mode loopback --passphrase '' --detach-sign -u "$fp!" -o - "$out/plan-$n.bin" 2>/dev/null | hex > "$out/plan-$n.sig.hex"
done
