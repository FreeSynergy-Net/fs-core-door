//! Rows of the plan key: made once, read strictly, never the stamp key, and its signature passes the SAME verifier the install helper uses.
//!
//! Pattern: Test rows over the real node (private folder, key-file part) and the real verifier of `fs-core-door-signing`.

#![cfg(all(unix, fs_core_os_fake))]

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::Duration;

use fs_core_door_plan_key::{PlanKeyError, PlanKeyFile};
use fs_core_door_service::PlanKey as _;
use fs_core_door_signing::{KeyPlanVerifier, PlanVerifier as _, TrustedKeys};
use fs_core_os::PlanId;
use fs_core_time::Utc;
use pgp::composed::{Deserializable as _, SignedPublicKey};
use pgp::ser::Serialize as _;

const PLAN: &[u8] = include_bytes!("../../fs-core-door-signing/tests/data/plan-ok.bin");

fn private(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> Utc {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Utc::from_millis(i64::try_from(ms).unwrap())
}

/// The 32 bytes of the Ed25519 public key inside a certificate.
fn public_bytes(certificate: &[u8]) -> [u8; 32] {
    let cert = SignedPublicKey::from_bytes(Cursor::new(certificate)).unwrap();
    let mut out = Vec::new();
    pgp::types::KeyDetails::public_params(&cert.primary_key)
        .to_writer(&mut out)
        .unwrap();
    out[out.len() - 32..].try_into().unwrap()
}

#[test]
fn the_key_is_made_once_and_a_second_create_never_replaces_it() {
    let dir = private("plan-key-once");
    let first = PlanKeyFile::create(&dir).unwrap();
    assert_eq!(first.fingerprint.len(), 40);
    assert_eq!(PlanKeyFile::create(&dir).unwrap_err(), PlanKeyError::Exists);
    let loaded = PlanKeyFile::load(&dir, &[1; 32]).unwrap();
    assert_eq!(loaded.public().unwrap(), first);
}

#[test]
fn a_signature_of_the_plan_key_passes_the_helpers_own_verifier_for_exactly_the_plan_bytes() {
    let dir = private("plan-key-verify");
    let public = PlanKeyFile::create(&dir).unwrap();
    let key = PlanKeyFile::load(&dir, &[1; 32]).unwrap();
    let signature = key.sign(PLAN).unwrap();
    let keys = TrustedKeys::from_text_for_kit(&format!(
        "fs-signing-keys/1\nkey plan {} 0 - {}\n",
        public.fingerprint,
        hex(&public.certificate)
    ))
    .unwrap();
    let verifier = KeyPlanVerifier::new(keys, Duration::ZERO);
    let id = PlanId::of_plan(PLAN);
    let verified = verifier
        .verify(&id, Cursor::new(PLAN.to_vec()), &signature, now())
        .unwrap();
    assert_eq!(verified.bytes(), PLAN);
    assert_eq!(verified.fingerprint(), public.fingerprint);
    // other bytes under the same signature are refused
    let mut other = PLAN.to_vec();
    other.push(b'\n');
    assert!(
        verifier
            .verify(&PlanId::of_plan(&other), Cursor::new(other), &signature, now())
            .is_err()
    );
}

#[test]
fn a_plan_key_with_the_public_part_of_the_stamp_key_is_refused() {
    let dir = private("plan-key-same");
    let public = PlanKeyFile::create(&dir).unwrap();
    let stamp = public_bytes(&public.certificate);
    assert_eq!(
        PlanKeyFile::load(&dir, &stamp).unwrap_err(),
        PlanKeyError::SameAsStampKey
    );
}

#[test]
fn a_loose_or_missing_key_file_is_refused_and_the_debug_text_shows_no_key() {
    let dir = private("plan-key-loose");
    assert_eq!(
        PlanKeyFile::load(&dir, &[1; 32]).unwrap_err(),
        PlanKeyError::Missing
    );
    PlanKeyFile::create(&dir).unwrap();
    std::fs::set_permissions(dir.join("plan.key"), std::fs::Permissions::from_mode(0o644))
        .unwrap();
    assert_eq!(
        PlanKeyFile::load(&dir, &[1; 32]).unwrap_err(),
        PlanKeyError::Unsafe
    );
    std::fs::set_permissions(dir.join("plan.key"), std::fs::Permissions::from_mode(0o600))
        .unwrap();
    let key = PlanKeyFile::load(&dir, &[1; 32]).unwrap();
    assert_eq!(format!("{key:?}"), "PlanKeyFile(..)");
}

#[test]
fn a_folder_that_is_not_private_gets_no_key() {
    let dir = private("plan-key-open");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(PlanKeyFile::create(&dir).unwrap_err(), PlanKeyError::Folder);
}
