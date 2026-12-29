mod common;

use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::all::OP_RETURN;
use bitcoin::script::{PushBytes, PushBytesBuf};
use bitcoin::transaction::Version;
use bitcoin::{Amount, OutPoint, ScriptBuf, Sequence, TxIn, TxOut, Txid, Witness};
use charms_client::attestation::test_support::{keygen_falcon_1024, sign_falcon_1024};
use charms_client::bitcoin_tx::{LitecoinTx, SPELL_MARKER};
use charms_client::tx::{Chain, EnchantedTx as _, Tx, to_serialized_pv};
use charms_client::{
    CURRENT_VERSION, NormalizedSpell, SpellProverInput, VerificationPins,
    is_correct_with_trusted_pins,
};
use charms_sdk::data::{AppInput, B32, Data, UtxoId, util};
use common::funding_tx;
use rand_chacha::ChaCha20Rng;
use rand_chacha::rand_core::SeedableRng;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

const APP_ID: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const DEST: &str = "0014000000000000000000000000000000000000000000";
const SCROLL_DEST: &str = "51205c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c";
const SPELL_VK: [u8; 32] = [0; 32];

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
    render(
        include_str!("../spells/lock.yaml"),
        &[
            ("funding_utxo", &UtxoId(funding.tx_id(), 0).to_string()),
            ("amount", &amount.to_string()),
            ("zkltc_litoshis", "5460"),
            ("zkltc_dest", DEST),
            ("app_id", APP_ID),
            ("app_vk", app_vk),
        ],
    )
}

/// Unlocks the scroll and zkLTC that `lock` created, funded by its change output.
fn unlock_spell(lock: &Tx, app_vk: &str, amount: u64) -> NormalizedSpell {
    let utxo = |vout| UtxoId(lock.tx_id(), vout).to_string();
    render(
        include_str!("../spells/unlock.yaml"),
        &[
            ("funding_utxo", &utxo(2)),
            ("scroll_utxo", &utxo(1)),
            ("zkltc_utxo", &utxo(0)),
            ("amount", &amount.to_string()),
            ("ltc_dest", DEST),
            ("app_id", APP_ID),
            ("app_vk", app_vk),
        ],
    )
}

/// Stands in for the Charms spell checker with a test Falcon key that `pins` trusts.
struct SpellChecker {
    secret_key: Vec<u8>,
    pins: VerificationPins,
}

impl SpellChecker {
    fn new() -> Self {
        let (secret_key, public_key) = keygen_falcon_1024(&mut ChaCha20Rng::seed_from_u64(16));
        let pins = VerificationPins {
            v16_falcon_pubkey: Some(public_key),
            scrolls_litecoin_vk: [0x5c; 32],
            scrolls_dogecoin_vk: [0x5d; 32],
            ..VerificationPins::default()
        };
        Self { secret_key, pins }
    }

    fn check(
        &self,
        spell: NormalizedSpell,
        prev_txs: Vec<Tx>,
        wasm: &[u8],
    ) -> anyhow::Result<bool> {
        let input = SpellProverInput {
            self_spell_vk: SPELL_VK,
            prev_txs,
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
        is_correct_with_trusted_pins(&input, &self.pins)
    }

    /// The Litecoin transaction that carries `spell` and its proof, plus a change output.
    fn prove(&self, spell: &NormalizedSpell, change: u64) -> Tx {
        let input = spell
            .tx
            .ins
            .iter()
            .flatten()
            .map(|utxo| TxIn {
                previous_output: OutPoint::new(Txid::from_byte_array(utxo.0.0), utxo.1),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::new(),
            })
            .collect();
        let mut output: Vec<TxOut> = spell
            .tx
            .coins
            .iter()
            .flatten()
            .map(|coin| TxOut {
                value: Amount::from_sat(coin.amount),
                script_pubkey: ScriptBuf::from_bytes(coin.dest.clone()),
            })
            .collect();
        output.push(TxOut {
            value: Amount::from_sat(change),
            script_pubkey: ScriptBuf::from_bytes(hex::decode(DEST).unwrap()),
        });

        let public_values = to_serialized_pv(CURRENT_VERSION, &SPELL_VK, spell);
        let proof = sign_falcon_1024(
            &self.secret_key,
            &public_values,
            &mut ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
        // Charms rejects a carried spell with inputs and refills ins and coins from the tx.
        let mut carried = spell.clone();
        carried.tx.ins = None;
        carried.tx.coins = None;
        let payload = PushBytesBuf::try_from(util::write(&(carried, proof)).unwrap()).unwrap();
        output.push(TxOut {
            value: Amount::ZERO,
            script_pubkey: ScriptBuf::builder()
                .push_opcode(OP_RETURN)
                .push_slice(<&PushBytes>::try_from(SPELL_MARKER).unwrap())
                .push_slice(payload)
                .into_script(),
        });

        Tx::Litecoin(LitecoinTx::new(bitcoin::Transaction {
            version: Version::TWO,
            lock_time: LockTime::ZERO,
            input,
            output,
        }))
    }
}

fn release_wasm() -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("target/wasm32-wasip1/release/zkltc.wasm");
    std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn rejected_by_the_app(result: anyhow::Result<bool>) -> bool {
    result.is_err_and(|err| format!("{err:#}").contains("all apps should run successfully"))
}

/// `Ok(false)` means every app accepted and only the teeVM Scrolls key attestation, which
/// needs the network, is missing.
#[test]
#[ignore = "needs the release wasm: cargo build --locked --release --target wasm32-wasip1"]
fn charms_checks_the_lock_spell_against_the_release_wasm() {
    let wasm = release_wasm();
    let vk = hex::encode(Sha256::digest(&wasm));
    let checker = SpellChecker::new();
    let litecoin = funding_tx(Chain::Litecoin);

    let lock = lock_spell(&litecoin, &vk, 100_000);
    assert!(
        !checker
            .check(lock.clone(), vec![litecoin.clone()], &wasm)
            .unwrap()
    );

    let mut overmint = lock;
    overmint.tx.outs[0] = BTreeMap::from([(1, Data::from(&100_001u64))]);
    assert!(rejected_by_the_app(checker.check(
        overmint,
        vec![litecoin],
        &wasm
    )));

    let other_chain = funding_tx(Chain::Dogecoin);
    let other_chain_lock = lock_spell(&other_chain, &vk, 100_000);
    assert!(rejected_by_the_app(checker.check(
        other_chain_lock,
        vec![other_chain],
        &wasm
    )));
}

#[test]
#[ignore = "needs the release wasm: cargo build --locked --release --target wasm32-wasip1"]
fn charms_checks_the_unlock_spell_against_the_release_wasm() {
    let wasm = release_wasm();
    let vk = hex::encode(Sha256::digest(&wasm));
    let checker = SpellChecker::new();

    let mut lock = lock_spell(&funding_tx(Chain::Litecoin), &vk, 100_000);
    lock.tx.coins.as_mut().unwrap()[1].dest = hex::decode(SCROLL_DEST).unwrap();
    let lock_tx = checker.prove(&lock, 500_000);

    let unlock = unlock_spell(&lock_tx, &vk, 100_000);
    assert!(
        checker
            .check(unlock.clone(), vec![lock_tx.clone()], &wasm)
            .unwrap()
    );

    let mut underburn = unlock;
    underburn.tx.outs[0] = BTreeMap::from([(1, Data::from(&1u64))]);
    assert!(rejected_by_the_app(checker.check(
        underburn,
        vec![lock_tx],
        &wasm
    )));
}
