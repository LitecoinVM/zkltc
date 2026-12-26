use anyhow::{Context, ensure};
use charms_sdk::data::{
    App, Charms, Data, NativeOutput, SCROLL, TOKEN, Transaction, sum_token_amount,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

/// Charms passes each previous transaction as its chain-tagged `Tx` enum.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PrevTx {
    Litecoin(IgnoredAny),
}

/// The contract of both `t/<identity>/<vk>` (zkLTC) and `s/<identity>/<vk>` (its scrolls).
pub fn app_contract(app: &App, tx: &Transaction, _x: &Data, _w: &Data) -> bool {
    match check(app, tx) {
        Ok(()) => true,
        Err(err) => {
            eprintln!("zkLTC contract not satisfied: {err:#}");
            false
        }
    }
}

fn check(app: &App, tx: &Transaction) -> anyhow::Result<()> {
    ensure!(
        matches!(app.tag, TOKEN | SCROLL),
        "unsupported app tag {:?}",
        app.tag
    );
    ensure!(
        hosted_on_litecoin(tx),
        "zkLTC mints and burns only on Litecoin"
    );

    let token = App {
        tag: TOKEN,
        ..app.clone()
    };
    let scroll = App {
        tag: SCROLL,
        ..app.clone()
    };
    let ins = || tx.ins.iter().map(|(_, charms)| charms);

    let minted = i128::from(sum_token_amount(&token, tx.outs.iter())?)
        - i128::from(sum_token_amount(&token, ins())?);
    let locked = litoshis(&scroll, tx.outs.iter(), tx.coin_outs.as_deref())?
        - litoshis(&scroll, ins(), tx.coin_ins.as_deref())?;
    ensure!(
        minted == locked,
        "zkLTC supply changed by {minted} but scroll LTC changed by {locked}"
    );
    Ok(())
}

fn hosted_on_litecoin(tx: &Transaction) -> bool {
    tx.ins
        .first()
        .and_then(|(utxo, _)| tx.prev_txs.get(&utxo.0))
        .is_some_and(|prev| prev.value::<PrevTx>().is_ok())
}

fn litoshis<'a>(
    scroll: &App,
    charms: impl Iterator<Item = &'a Charms>,
    coins: Option<&[NativeOutput]>,
) -> anyhow::Result<i128> {
    let coins = coins.context("native coin amounts are missing")?;
    charms
        .enumerate()
        .filter(|(_, charms)| charms.contains_key(scroll))
        .map(|(i, _)| {
            let coin = coins
                .get(i)
                .with_context(|| format!("scroll {i} has no coin"))?;
            Ok(i128::from(coin.amount))
        })
        .sum()
}
