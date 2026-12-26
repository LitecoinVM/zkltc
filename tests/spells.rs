mod common;

use charms_client::tx::{Chain, EnchantedTx as _, Tx};
use charms_client::{
    NormalizedSpell, SpellProverInput, VerificationPins, is_correct_with_trusted_pins,
};
use charms_sdk::data::{AppInput, B32, Data, UtxoId};
use common::funding_tx;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

const APP_ID: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const DEST: &str = "0014000000000000000000000000000000000000000000";

fn render(template: &str, vars: &[(&str, &str)]) -> NormalizedSpell {
    let yaml = vars
        .iter()
        .fold(template.to_string(), |yaml, (key, value)| {
            yaml.replace(&format!("${{{key}}}"), value)
        });
    assert!(!yaml.contains("${"), "unset variable in {yaml}");
    serde_yaml::from_str(&yaml).unwrap()
}

fn lock_spell(funding: &Tx, app_vk: &str, amount: u64) -> NormalizedSpell {
    let funding_utxo = UtxoId(funding.tx_id(), 0).to_string();
    render(
        include_str!("../spells/lock.yaml"),
        &[
            ("funding_utxo", &funding_utxo),
            ("amount", &amount.to_string()),
            ("zkltc_litoshis", "546"),
            ("zkltc_dest", DEST),
            ("app_id", APP_ID),
            ("app_vk", app_vk),
        ],
    )
}

#[test]
fn unlock_spell_renders() {
    let utxo = |vout| UtxoId(funding_tx(Chain::Litecoin).tx_id(), vout).to_string();
    let spell = render(
        include_str!("../spells/unlock.yaml"),
        &[
            ("funding_utxo", &utxo(0)),
            ("scroll_utxo", &utxo(1)),
            ("zkltc_utxo", &utxo(2)),
            ("amount", "100000"),
            ("ltc_dest", DEST),
            ("app_id", APP_ID),
            ("app_vk", APP_ID),
        ],
    );
    assert_eq!(spell.app_public_inputs.len(), 2);
    assert_eq!(spell.tx.ins.map(|ins| ins.len()), Some(3));
}

fn check(spell: NormalizedSpell, funding: Tx, wasm: &[u8]) -> anyhow::Result<bool> {
    let pins = VerificationPins {
        scrolls_litecoin_vk: [0x5c; 32],
        scrolls_dogecoin_vk: [0x5d; 32],
        ..VerificationPins::default()
    };
    let input = SpellProverInput {
        self_spell_vk: [0; 32],
        prev_txs: vec![funding],
        spell,
        tx_ins_beamed_source_utxos: BTreeMap::new(),
        app_input: Some(AppInput {
            app_binaries: BTreeMap::from([(B32(Sha256::digest(wasm).into()), wasm.to_vec())]),
            app_private_inputs: BTreeMap::new(),
            app_signatures: BTreeMap::new(),
        }),
        v16_pubkey_attestation: None,
        scroll_attestations: None,
        scroll_chain: None,
    };
    is_correct_with_trusted_pins(&input, &pins)
}

fn rejected_by_the_app(result: anyhow::Result<bool>) -> bool {
    result.is_err_and(|err| format!("{err:#}").contains("all apps should run successfully"))
}

/// `Ok(false)` means every app accepted and only the teeVM Scrolls key attestation, which
/// needs the network, is missing.
#[test]
#[ignore = "needs the release wasm: cargo build --locked --release --target wasm32-wasip1"]
fn charms_checks_the_lock_spell_against_the_release_wasm() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("target/wasm32-wasip1/release/zkltc.wasm");
    let wasm = std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let vk = hex::encode(Sha256::digest(&wasm));
    let litecoin = funding_tx(Chain::Litecoin);

    let lock = lock_spell(&litecoin, &vk, 100_000);
    assert!(!check(lock.clone(), litecoin.clone(), &wasm).unwrap());

    let mut overmint = lock;
    overmint.tx.outs[0] = BTreeMap::from([(1, Data::from(&100_001u64))]);
    assert!(rejected_by_the_app(check(overmint, litecoin, &wasm)));

    let dogecoin = funding_tx(Chain::Dogecoin);
    let on_dogecoin = lock_spell(&dogecoin, &vk, 100_000);
    assert!(rejected_by_the_app(check(on_dogecoin, dogecoin, &wasm)));
}
