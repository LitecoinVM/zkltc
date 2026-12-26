mod common;

use charms_client::tx::{Chain, EnchantedTx as _, Tx};
use charms_sdk::data::{
    App, B32, Charms, Data, NFT, NativeOutput, SCROLL, TOKEN, Transaction, UtxoId,
};
use common::funding_tx;
use std::collections::BTreeMap;
use zkltc::app_contract;

const ZKLTC: B32 = B32([7; 32]);
const OTHER: B32 = B32([8; 32]);
const VK: B32 = B32([9; 32]);

fn app(tag: char, identity: B32) -> App {
    App {
        tag,
        identity,
        vk: VK,
    }
}

#[derive(Default)]
struct Spend {
    scrolls_in: Vec<u64>,
    scrolls_out: Vec<u64>,
    zkltc_in: u64,
    zkltc_out: u64,
    scroll_identity: Option<B32>,
}

fn coin(amount: u64) -> NativeOutput {
    NativeOutput {
        amount,
        dest: Vec::new(),
        content: None,
    }
}

fn transaction(host: &Tx, spend: &Spend) -> Transaction {
    let scroll = app(SCROLL, spend.scroll_identity.clone().unwrap_or(ZKLTC));
    let scroll_charm = || Charms::from([(scroll.clone(), Data::empty())]);
    let zkltc_charm = |amount: u64| Charms::from([(app(TOKEN, ZKLTC), Data::from(&amount))]);

    let mut ins = vec![(Charms::new(), coin(1_000_000))];
    ins.extend(
        spend
            .scrolls_in
            .iter()
            .map(|&litoshis| (scroll_charm(), coin(litoshis))),
    );
    if spend.zkltc_in > 0 {
        ins.push((zkltc_charm(spend.zkltc_in), coin(5460)));
    }
    let mut outs: Vec<_> = spend
        .scrolls_out
        .iter()
        .map(|&litoshis| (scroll_charm(), coin(litoshis)))
        .collect();
    if spend.zkltc_out > 0 {
        outs.push((zkltc_charm(spend.zkltc_out), coin(5460)));
    }
    outs.push((Charms::new(), coin(10_000)));

    let txid = host.tx_id();
    let (in_charms, coin_ins): (Vec<_>, Vec<_>) = ins.into_iter().unzip();
    let (out_charms, coin_outs): (Vec<_>, Vec<_>) = outs.into_iter().unzip();
    Transaction {
        ins: (0..)
            .map(|vout| UtxoId(txid, vout))
            .zip(in_charms)
            .collect(),
        refs: Vec::new(),
        outs: out_charms,
        coin_ins: Some(coin_ins),
        coin_outs: Some(coin_outs),
        prev_txs: BTreeMap::from([(txid, Data::from(host))]),
        app_public_inputs: BTreeMap::new(),
    }
}

fn accepted_on(chain: Chain, spend: Spend) -> bool {
    let tx = transaction(&funding_tx(chain), &spend);
    let [token, scroll] = [TOKEN, SCROLL]
        .map(|tag| app_contract(&app(tag, ZKLTC), &tx, &Data::empty(), &Data::empty()));
    assert_eq!(token, scroll, "the zkLTC and scroll apps disagree");
    token
}

fn accepted(spend: Spend) -> bool {
    accepted_on(Chain::Litecoin, spend)
}

#[test]
fn locking_ltc_mints_the_same_zkltc() {
    assert!(accepted(Spend {
        scrolls_out: vec![100_000],
        zkltc_out: 100_000,
        ..Spend::default()
    }));
}

#[test]
fn burning_zkltc_unlocks_the_same_ltc() {
    assert!(accepted(Spend {
        scrolls_in: vec![100_000],
        zkltc_in: 100_000,
        ..Spend::default()
    }));
}

#[test]
fn partial_unlock_relocks_the_rest() {
    assert!(accepted(Spend {
        scrolls_in: vec![100_000],
        scrolls_out: vec![40_000],
        zkltc_in: 100_000,
        zkltc_out: 40_000,
        ..Spend::default()
    }));
}

#[test]
fn moving_ltc_between_scrolls_keeps_the_supply() {
    assert!(accepted(Spend {
        scrolls_in: vec![30_000, 70_000],
        scrolls_out: vec![100_000],
        ..Spend::default()
    }));
}

#[test]
fn minting_more_or_less_than_locked_fails() {
    for zkltc_out in [99_999, 100_001] {
        assert!(!accepted(Spend {
            scrolls_out: vec![100_000],
            zkltc_out,
            ..Spend::default()
        }));
    }
}

#[test]
fn minting_without_a_scroll_fails() {
    assert!(!accepted(Spend {
        zkltc_out: 100_000,
        ..Spend::default()
    }));
}

#[test]
fn unlocking_without_burning_fails() {
    assert!(!accepted(Spend {
        scrolls_in: vec![100_000],
        ..Spend::default()
    }));
    assert!(!accepted(Spend {
        scrolls_in: vec![100_000],
        zkltc_in: 99_999,
        ..Spend::default()
    }));
}

#[test]
fn another_apps_scroll_backs_nothing() {
    assert!(!accepted(Spend {
        scrolls_out: vec![100_000],
        zkltc_out: 100_000,
        scroll_identity: Some(OTHER),
        ..Spend::default()
    }));
}

#[test]
fn scrolls_on_other_chains_back_nothing() {
    for chain in [Chain::Dogecoin, Chain::Bitcoin] {
        let lock = Spend {
            scrolls_out: vec![100_000],
            zkltc_out: 100_000,
            ..Spend::default()
        };
        assert!(!accepted_on(chain, lock), "{}", chain.as_ref());
    }
}

#[test]
fn a_missing_host_transaction_fails() {
    let lock = Spend {
        scrolls_out: vec![100_000],
        zkltc_out: 100_000,
        ..Spend::default()
    };
    let mut tx = transaction(&funding_tx(Chain::Litecoin), &lock);
    tx.prev_txs.clear();
    assert!(!app_contract(
        &app(TOKEN, ZKLTC),
        &tx,
        &Data::empty(),
        &Data::empty()
    ));
}

#[test]
fn other_tags_are_rejected() {
    let lock = Spend {
        scrolls_out: vec![100_000],
        zkltc_out: 100_000,
        ..Spend::default()
    };
    let tx = transaction(&funding_tx(Chain::Litecoin), &lock);
    assert!(!app_contract(
        &app(NFT, ZKLTC),
        &tx,
        &Data::empty(),
        &Data::empty()
    ));
}
