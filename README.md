# Solana Bounty Escrow

A Solana Anchor (`anchor-lang` 1.2.2) Bounty Escrow smart contract with `litesvm` Rust integration tests and an async Python Devnet WebSocket event indexer.

## Architecture

The program (`solana_bounty_escrow`) manages trustless SOL bounties between **sponsors** and **builders**:

1. **`create_bounty(bounty_id, title, reward_lamports)`**: Initializes a `BountyAccount` PDA and transfers `reward_lamports` of SOL from the sponsor into a dedicated vault PDA. Emits `BountyCreated`.
2. **`submit_work(submission_url)`**: Allows a builder to submit a GitHub/demo URL while the bounty is `Open`, transitioning status to `Submitted` and recording `builder`. Emits `WorkSubmitted`.
3. **`approve_and_payout()`**: Restricted to the `sponsor` (`has_one = sponsor`) when status is `Submitted`. Transfers all escrowed SOL from the vault PDA to the `builder` and marks status `Completed`. Emits `BountyPaid`.
4. **`cancel_bounty()`**: Restricted to the `sponsor` when status is `Open`. Refunds all escrowed SOL from the vault PDA back to the sponsor and closes `BountyAccount`.

### PDA Seed Derivations

| Account | Seeds | Purpose |
| --- | --- | --- |
| `BountyAccount` | `[b"bounty", sponsor.key().as_ref(), &bounty_id.to_le_bytes()]` | Stores bounty metadata, status, builder, and bumps |
| `vault` (`SystemAccount`) | `[b"vault", bounty.key().as_ref()]` | Holds escrowed SOL for the bounty |

## Running Tests (`litesvm`)

Integration tests live in `programs/solana-bounty-escrow/tests/test_initialize.rs` and run against the compiled `.so` using `litesvm`:

```bash
anchor test
```

## Python Devnet Event Indexer

The async indexer in `indexer/watch_bounties.py` subscribes to Solana Devnet WebSocket logs (`logs_subscribe`) for the program ID and outputs structured JSON lines for `BountyCreated`, `WorkSubmitted`, and `BountyPaid` events.

```bash
cd indexer
python3 -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
python watch_bounties.py
```

Optional environment variables:
- `SOLANA_WS_URL` (default: `wss://api.devnet.solana.com`)
- `BOUNTY_PROGRAM_ID` (default: `E3Ahwwp1HuMZgFmgZHBT75kzfeKqD35E65VqpAmTmbnw`)

## Devnet Deployment

```bash
solana config set --url devnet
anchor build
anchor deploy --provider.cluster devnet
```
