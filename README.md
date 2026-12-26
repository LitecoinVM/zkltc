# zkLTC

zkLTC is a [Charms](https://charms.dev) token backed 1:1 by Litecoin. Locking LTC in a Charms Scrolls output mints the same amount of zkLTC. Burning zkLTC unlocks the same amount of LTC. One zkLTC unit is one litoshi.

The contract does nothing else. It has no admin key, no fee, no governance, and no upgrade path.

## The 1:1 invariant

One identity and one verification key name two Charms apps.

| App | Role |
| --- | --- |
| `t/<identity>/<vk>` | The zkLTC token |
| `s/<identity>/<vk>` | A scroll, the Litecoin output that holds locked LTC |

Both apps run the contract in [`src/lib.rs`](src/lib.rs). It accepts a spell only when both rules hold.

1. The spell is hosted on Litecoin. The transaction that created the spell's first input is a Litecoin transaction.
2. The zkLTC supply changes by exactly the LTC held in `s/<identity>/<vk>` outputs. Minted zkLTC (outputs minus inputs) equals the litoshis newly locked in scrolls. Burned zkLTC equals the litoshis unlocked.

It rejects every other tag. Scrolls of any other app count for nothing.

Charms runs the contract for every spell that spends or creates a scroll and for every spell that changes the zkLTC supply. A plain zkLTC transfer is balanced, so it does not run the contract. zkLTC can move and beam to other chains like any Charms token.

Charms v16 enforces the rest. Every output that carries the `s` charm must be listed in `tx.scrolls`, and Charms binds its address to the Scrolls key that teeVM attests. teeVM signs a spend of a scroll output only for a transaction with a valid v16 spell. So locked LTC leaves a scroll only when this contract accepts.

The Litecoin rule exists because a scroll on another chain holds that chain's coin. zkLTC minted against DOGE or ADA could otherwise beam to Litecoin and redeem real LTC.

## Lock and unlock

[`spells/lock.yaml`](spells/lock.yaml) locks `amount` litoshis in output 1, a scroll, and mints `amount` zkLTC to output 0. The scroll `dest` stays empty. `charms spell prove` fills in the attested Scrolls address.

[`spells/unlock.yaml`](spells/unlock.yaml) spends a scroll that holds `amount` litoshis and a zkLTC output that holds `amount` zkLTC. It burns the zkLTC and pays the litoshis to `ltc_dest`. The prover gets the scroll input signed by teeVM. A partial unlock adds a scroll output for the rest and burns only the unlocked amount.

| Variable | Value |
| --- | --- |
| `funding_utxo` | A plain LTC output (`txid:vout`) that pays the fee |
| `amount` | Litoshis to lock or unlock |
| `zkltc_litoshis` | LTC carried by the zkLTC output, at least the dust limit |
| `zkltc_dest`, `ltc_dest` | `charms util dest --addr <litecoin address>` |
| `scroll_utxo`, `zkltc_utxo` | The scroll and the zkLTC output to spend |
| `app_id`, `app_vk` | The zkLTC identity and verification key |

```sh
ltc_address=<your Litecoin address> funding_tx_hex=<raw transaction of funding_utxo>
export app_bin=$(charms app build)
export app_vk=$(charms app vk "$app_bin")
export app_id=<zkLTC identity> funding_utxo=<txid:vout> amount=100000 zkltc_litoshis=1000
export zkltc_dest=$(charms util dest --addr "$ltc_address")

envsubst < spells/lock.yaml | charms spell check --chain litecoin \
  --app-bins "$app_bin" --prev-txs "$funding_tx_hex"
envsubst < spells/lock.yaml | charms spell prove --chain litecoin \
  --app-bins "$app_bin" --prev-txs "$funding_tx_hex" --change-address "$ltc_address"
```

`spell check` runs the contract locally. It warns that the Scrolls key is not attested yet, because only `spell prove` asks teeVM for it. `spell prove` needs an ICP identity, through `--identity` or `CHARMS_ICP_IDENTITY`.

## Build and test

`rust-toolchain.toml` pins Rust 1.101.0 with the `wasm32-wasip1` target.

```sh
cargo build --locked --release --target wasm32-wasip1   # same as charms app build
cargo test --locked
cargo test --locked -- --ignored   # runs the release wasm through charms-client
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

The wasm lands in `target/wasm32-wasip1/release/zkltc.wasm`. The ignored tests check both spells against it through the same `charms-client` call that `charms spell check` makes.

## Identity and verification key

zkLTC is an unversioned Charms app. Its verification key is the SHA-256 of the wasm.

```sh
charms app vk target/wasm32-wasip1/release/zkltc.wasm   # same as sha256sum
```

- No key can change the contract. A change to the code, a dependency, or the toolchain gives a new vk and so a separate zkLTC. Moving to it means unlocking and locking again.
- The build is reproducible. `trim-paths` keeps machine paths out of the wasm, and `Cargo.lock` and `rust-toolchain.toml` pin the rest. Anyone can rebuild and compare the vk.
- The contract does not check the identity. Each `(identity, vk)` pair is its own zkLTC, backed only by its own scrolls. Pick one identity, publish it with the vk, and use both in every spell. Charms apps usually take the SHA-256 of a UTXO, `echo -n "$txid:$vout" | sha256sum`.

## Limitations

- Charms v16 is not on crates.io yet. `charms-sdk` is pinned to a commit of [CharmsDev/charms](https://github.com/CharmsDev/charms). Install the `charms` CLI from that repository.
- Never beam a scroll output. Charms cannot spend a beamed-out output again, so its LTC is stranded while its zkLTC stays in circulation. Apps cannot see which outputs a spell beams, so the contract cannot refuse it. The fix belongs in Charms.
- Locked LTC depends on teeVM. If teeVM can no longer sign for the Scrolls key, coins in scrolls are stuck.
- Litecoin's dust limit applies to scrolls. A partial unlock cannot leave less than the dust limit in the new scroll.
