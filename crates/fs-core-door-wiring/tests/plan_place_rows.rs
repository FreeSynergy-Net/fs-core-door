//! Rows of the door's plan placing: sign, prove with the helper's own verifier, place the pair; nothing stands unless all three held.
//!
//! Pattern: Test rows with the REAL door stamp, the REAL signing word, the REAL verifier and the REAL private folder; only the key
//! that signs is a fixture (a made-up key, signature made with GnuPG over the fixture plan), since the signing key adapter is its own crate.

#![cfg(all(unix, fs_core_os_fake))]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use fs_core_door_service::{
    Approval, KeyUnavailable, PlanKey, PlanSigner, PlanView, SignAsk, SignAudit, SignReason,
};
use fs_core_door_signing::{KeyPlanVerifier, TrustedKeys};
use fs_core_door_service::PlanReader;
use fs_core_door_wiring::{PlanPlacer, SignAndPlace};
use fs_core_door_wiring_kit::TestDoor;
use fs_core_os::PlanId;
use fs_core_time::Utc;
use fs_core_value::Reference;

const PLAN: &[u8] = include_bytes!("../../fs-core-door-signing/tests/data/plan-ok.bin");
const SIG: &str = include_str!("../../fs-core-door-signing/tests/data/plan-ok.sig.hex");
const OTHER_SIG: &str = include_str!("../../fs-core-door-signing/tests/data/plan-other.sig.hex");
const KEY_P: &str = include_str!("../../fs-core-door-signing/tests/data/key-p.pub.hex");
const PRINT_P: &str = include_str!("../../fs-core-door-signing/tests/data/plan-p.fingerprint");

fn unhex(text: &str) -> Vec<u8> {
    let text = text.trim();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// The key that signs: a fixture signature (the key adapter is another crate).
struct Fixture(&'static str);
impl PlanKey for Fixture {
    fn sign(&self, _bytes: &[u8]) -> Result<Vec<u8>, KeyUnavailable> {
        Ok(unhex(self.0))
    }
}

/// The fixture plan is older than the plan format (it has no repository line), so the typed reader has its own rows elsewhere and this
/// file reads the one fixture plan with a plain view.
struct Reads;
impl PlanReader for Reads {
    fn view(&self, bytes: &[u8]) -> Option<PlanView> {
        (bytes == PLAN).then(|| PlanView {
            package: "tasks".to_owned(),
            version: "1.2.3".to_owned(),
            source: "repo-a".to_owned(),
            digest: "00".repeat(32),
        })
    }
}

struct Yes;
impl Approval for Yes {
    fn approves(&self, _: &Reference, _: &PlanId, _: &PlanView) -> bool {
        true
    }
}

#[derive(Default)]
struct Audit(Mutex<Vec<SignReason>>);
impl SignAudit for Audit {
    fn signed(&self, _: &Reference, _: &PlanId, _: &PlanView) {}
    fn refused(&self, _: &Reference, reason: SignReason) {
        self.0.lock().unwrap().push(reason);
    }
}

fn private(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn verifier() -> KeyPlanVerifier {
    let text = format!(
        "fs-signing-keys/1\nkey plan {} 0 - {}\n",
        PRINT_P.trim(),
        KEY_P.trim()
    );
    KeyPlanVerifier::new(
        TrustedKeys::from_text_for_kit(&text).unwrap(),
        Duration::ZERO,
    )
}

fn now() -> Utc {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Utc::from_millis(i64::try_from(ms).unwrap())
}

/// A person's ask from a stamp the real door made and the real client checked.
fn person_ask(name: &str, as_person: bool) -> SignAsk {
    let door = TestDoor::new(&private(&format!("{name}-door")), "host-x").unwrap();
    door.open_writes().unwrap();
    let stamp = door.stamp_for("person:a").unwrap();
    let call = door
        .client()
        .verify(&TestDoor::facts(), Some(&stamp))
        .unwrap();
    SignAsk::from_verified(&call, as_person)
}

fn run(name: &str, key: &Fixture, as_person: bool) -> (Result<PlanId, ()>, std::path::PathBuf) {
    let folder = private(name);
    let node = fs_core_os::this_node();
    let placer = PlanPlacer::open(node, &folder).unwrap();
    let (reader, audit, verify) = (Reads, Audit::default(), verifier());
    let signer = PlanSigner::new(&reader, &Yes, key, &audit, Duration::from_secs(60), 5);
    let result = SignAndPlace::new(&signer, &verify, &placer)
        .run(
            &person_ask(name, as_person),
            PLAN,
            Duration::from_secs(1),
            now(),
        )
        .map_err(|_| ());
    (result, folder)
}

fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

#[test]
fn a_person_approves_and_the_pair_stands_with_the_exact_bytes_under_the_content_address() {
    let (result, folder) = run("place-ok", &Fixture(SIG), true);
    let id = result.unwrap();
    assert_eq!(id, PlanId::of_plan(PLAN));
    let stem = id.to_hex();
    assert_eq!(
        names(&folder),
        [format!("{stem}.sig"), format!("{stem}.toml")]
    );
    assert_eq!(std::fs::read(folder.join(format!("{stem}.toml"))).unwrap(), PLAN);
    assert_eq!(std::fs::read(folder.join(format!("{stem}.sig"))).unwrap(), unhex(SIG));
}

#[test]
fn a_signature_the_helpers_verifier_would_refuse_places_nothing() {
    let (result, folder) = run("place-wrong-sig", &Fixture(OTHER_SIG), true);
    assert!(result.is_err());
    assert!(names(&folder).is_empty());
}

#[test]
fn an_ask_without_person_input_places_nothing() {
    let (result, folder) = run("place-no-input", &Fixture(SIG), false);
    assert!(result.is_err());
    assert!(names(&folder).is_empty());
}

#[test]
fn the_same_plan_placed_twice_is_the_same_two_files_and_a_different_file_under_the_name_is_refused() {
    let folder = private("place-twice");
    let node = fs_core_os::this_node();
    let placer = PlanPlacer::open(node, &folder).unwrap();
    let id = PlanId::of_plan(PLAN);
    placer.place(&id, PLAN, &unhex(SIG)).unwrap();
    placer.place(&id, PLAN, &unhex(SIG)).unwrap();
    assert!(placer.place(&id, PLAN, &unhex(OTHER_SIG)).is_err());
    assert!(placer.place(&id, b"other", &unhex(SIG)).is_err());
}

#[test]
fn a_folder_that_is_not_private_is_refused() {
    let folder = private("place-open");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(PlanPlacer::open(fs_core_os::this_node(), &folder).is_err());
}
