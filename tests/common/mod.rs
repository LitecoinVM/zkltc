use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::transaction::Version;
use bitcoin::{Amount, OutPoint, ScriptBuf, Sequence, TxIn, TxOut, Txid, Witness};
use charms_client::bitcoin_tx::{BitcoinTx, DogecoinTx, LitecoinTx};
use charms_client::tx::{Chain, Tx};

pub fn funding_tx(chain: Chain) -> Tx {
    let tx = bitcoin::Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::new(Txid::from_byte_array([9; 32]), 0),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        }],
        output: vec![TxOut {
            value: Amount::from_sat(1_000_000),
            script_pubkey: ScriptBuf::new(),
        }],
    };
    match chain {
        Chain::Litecoin => Tx::Litecoin(LitecoinTx::new(tx)),
        Chain::Dogecoin => Tx::Dogecoin(DogecoinTx::new(tx)),
        Chain::Bitcoin => Tx::Bitcoin(BitcoinTx::new(tx)),
        other => panic!("no funding transaction for {}", other.as_ref()),
    }
}
