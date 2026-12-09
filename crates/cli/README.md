# earn-vaults CLI

Operate vaults through the Rust SDK and JSON-RPC. Run `earn-vaults --help` for
subcommands, including `subscribe`, `validate-aum`, `redeem`, `fulfill-redeem`,
and `claim-redeem`. Lifecycle commands persist derived addresses in
`vault-state.json` (override with `--state`).

```sh
cargo build --bin earn-vaults
./target/debug/earn-vaults show <vault>
watch -n5 ./target/debug/earn-vaults show <vault>
```

`show` prints the `VaultSnapshot` with named fields, assets, positions, fees, and
the configured `max_aum`. It reads directly from the vault address without a state
file or keypair. Add `--user <pubkey>` to include that investor's shares and redeem value.
Use `--rpc <url>` or `SOLANA_RPC_URL` to select the cluster (default: mainnet).

Transactions without lookup tables use v1 (up to 4096 bytes). Supplying
`--lut` retains v0 and its 1232-byte limit. `--priority-fee` remains in
micro-lamports per CU; v1 converts it to a total lamport fee using the compute
limit. Without `--compute-limit`, v1 requests 200k CU per instruction, capped at
1.4M, and allows 64 MiB of loaded account data. Use an RPC and cluster supporting v1.

Share names now accept up to 50 UTF-8 bytes (symbols 5, URIs 200). Initialization
and metadata-update payloads grow by 25 bytes: deploy matching program and clients.
The metadata change alone needs no account migration. The current manual-asset
drift layout does require migration; see the [compatibility notes](../../docs/compatibility.md).

Set a manual asset's drift cap with `update-vault --curator KEYPAIR
--asset-index N --asset-max-drift-bps BPS` (1..=200, default 200). Revalidate AUM
after changing it. The cap bounds delegate `PriceOpaque` moves on the row;
deposit fees are set separately with `--entry-fee-bps`.

Set `update-vault --entry-fee-bps BPS` (0..=1000, default 0) to retain a fee on
non-bootstrap deposits. It requires `queued_redeem_fee_bps >= entry_fee_bps`
and, when instant redemption is enabled, `instant_redeem_fee_bps >= entry_fee_bps`.
Existing vaults read zero without migration. Set it only after the program
upgrade, pausing `Subscribe` first if a vault needs a nonzero fee across it.

Set `--max-aum <micro-numeraire>` on `init-vault` or `update-vault` to cap
post-deposit AUM. Initialization defaults to zero (uncapped). For updates,
omit the flag to preserve the cap or pass zero to remove it.

To export an unsigned emergency pause instruction for the upgrade multisig:

```sh
earn-vaults export-pause --authority SQUADS_VAULT_PDA --vault VAULT_ADDRESS
```

This prints JSON without RPC, state-file or keypair access. `--flags` defaults
to `7` (all three pause bits) and accepts `0..=7`. See the
[emergency pause runbook](../../docs/emergency-pause.md) for authorization,
proposal execution and recovery.

To sweep residual custody during teardown, once share supply and pending
redeems are both zero, run the curator-signed command for each listed asset or
written-off sink. The destination must be an existing token account for the mint:

```sh
earn-vaults --rpc RPC_URL sweep-idle \
  --curator CURATOR_KEYPAIR --vault VAULT_PUBKEY --mint ASSET_MINT \
  --destination-token-account DESTINATION_TOKEN_ACCOUNT
```

This command uses the supplied vault address without reading a state file.

To mark an Earn-only position using a delegate's Jupiter Earn PRICE grant:

```sh
earn-vaults --rpc RPC_URL --state vault-state.json price-opaque \
  --delegate DELEGATE_KEYPAIR --earn --slot POSITION_INDEX --value RAW_BASE_VALUE
```

Grant PRICE (`16`) on the Jupiter Earn program
(`jup3YeL8QhtSx1e253b2FDvsMNC87fDrgQZivbrndc9`); add EARN (`8`) if the same
delegate also deposits or withdraws. The slot must be enabled, non-debt, and
lender-only. Omitting `--earn` selects the vault-internal PRICE grant (`1`).
Scoped pricing requires the upgraded program; see the
[compatibility notes](../../docs/compatibility.md).

To mark seized collateral in sink slot 0 (`64 = SINK_TARGET | 0`):

```sh
earn-vaults --rpc RPC_URL --state vault-state.json price-opaque \
  --delegate DELEGATE_KEYPAIR --slot 64 --value RAW_BASE_VALUE \
  --custody CANONICAL_CUSTODY_ATA --expected-balance RAW_TOKEN_BALANCE
```

Use the custody balance that produced the valuation. Both flags are required
for sink pricing and cannot be combined with `--earn`. All pricing payloads now
include the balance field; upgrade clients with the program. Existing vaults
also require a separate account migration; see the compatibility notes above.

`update-vault --nest-route COMPOSER:RELAYER:OFT_STORE:SHARE_MINT` now forwards
the OFT store and receipt mint to bind the route. `--nest-route disabled` closes
a bound route. Management/performance fee updates automatically include the
share mint required by the upgraded program.

For an SVM CCIP lane, pass `update-vault --ccip-lane CHAIN_SELECTOR:MESSAGE_RECEIVER:TOKEN_OWNER`
with base58 keys. To convert a 40-byte lane to the SVM format, first close the
old policy with `update-vault --ccip-lane disabled`. EVM lanes use
`CHAIN_SELECTOR:RECEIVER`.

Amounts are raw integers: USD values use 6 decimals, token balances use the
asset's `decimals`, and NAV/HWM use the interface's `NAV_SCALE` fixed point.
Timestamps are Unix seconds; `last_priced_at` records the last on-chain pricing,
which can be older than the latest fetch. Fee estimates use the local clock.

For direct settlement, pass `subscribe --min-shares-out <raw-shares>` or
`redeem-direct --min-out <raw-base-tokens>` to bound the output. Both default
to zero (unbounded); use a minimum derived from your quote and slippage
tolerance for protection against execution-time price or fee changes.
`subscribe --max-entry-fee-bps <bps>` (default `0`) caps the entry fee accepted
on direct deposits (`SubscribeOutputBelowMinimum` if exceeded).
If the vault has a required JupiterLend position, the CLI uses the keeper's
cached prices. The keeper refreshes prices and then re-attests the position
before direct settlement.
On those vaults only the curator or a `PRICE` delegate may refresh prices: a
delegate keeper runs `validate-aum --signer KEYPAIR --delegate` (`vault::PRICE`)
or `--earn` (`jupiter_lend::PRICE` on Jupiter Earn).

`SubscribeDirect` encodes 19 bytes (tag, amount, `min_shares_out`,
`max_entry_fee_bps`). The program reads 17-byte legacy payloads as a 0-bps cap,
which fails once a vault enables `entry_fee_bps`. `RedeemDirect` encodes 17
bytes (tag, shares, `min_out`).

Queued `redeem --min-out <raw-base-tokens>` pins the state file's base mint and
requires the same minimum tokens-per-share rate on every partial fill. The
Rust SDK's queued `Subscribe` accepts `min_shares_out` (enforced at fulfillment)
and `max_entry_fee_bps` (27 bytes; 25-byte legacy payloads default to `0`,
enforced at enqueue and pinned through fulfillment). Zero `min_shares_out` opts
out of the output bound; redemption still pins the payout mint.

Queued request formats also change: `Subscribe` is 27 bytes (tag, amount,
nonce, minimum shares, maximum entry fee); `Redeem` is 57 bytes (tag, shares, nonce, minimum tokens,
payout mint). `Escrow` retains discriminator 3 and the same PDA, with its
102-byte header followed by `min_out`, `original_shares`, and `payout_mint`
(150 bytes total). Update account consumers for the extended layout.

Set `--queued-redeem-fee-bps 75` on `init-vault` or `update-vault` to charge
0.75% of settled queued shares, retained in the vault for remaining live and queued
holders. Initialization defaults to zero;
omitting the update flag leaves the rate unchanged, and passing zero disables
it. The allowed range is 0..=1,000 bps. `show` includes the configured rate.
Each fill uses the current rate, including requests queued before a rate change;
`min_out` applies to net proceeds. A request covering all remaining effective
supply pays no fee, including on partial fills. Fulfillment needs no fee accounts.
Instant exit fees also stay in the vault; the final exit pays no fee and the CLI
no longer creates a curator share ATA.

## Offerbook routes

Build a route for the state file's vault, then forward it through `protocol-cpi`:

```sh
earn-vaults offerbook set-yield-operator --operator OPERATOR_PUBKEY --out route.json
earn-vaults protocol-cpi --delegate DELEGATE_KEYPAIR --route-file route.json

earn-vaults offerbook set-yield-operator --operator none --out clear-route.json
earn-vaults offerbook extend-loan --loan LOAN_PUBKEY --out renewal-route.json
```

Naming an operator requires `YIELD`; clearing it requires `ESCROW`. Revoke the
operator explicitly: removing its delegate grant does not clear it. Renewal
requires `BORROW` and reads the loan and config over RPC to derive Offerbook's
18 accounts plus the vault's two policy accounts. Use this renewal layout only
after Offerbook upgrades to `736d809`. See the
[compatibility notes](../../docs/compatibility.md).
