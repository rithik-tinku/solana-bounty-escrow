use {
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::Instruction, system_program},
        AccountDeserialize, InstructionData, ToAccountMetas,
    },
    litesvm::LiteSVM,
    solana_bounty_escrow::{
        constants::{BOUNTY_SEED, VAULT_SEED},
        state::{BountyAccount, BountyStatus},
    },
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const PROGRAM_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_TARGET_TMPDIR"),
    "/../deploy/solana_bounty_escrow.so"
));

fn setup_svm() -> LiteSVM {
    let mut svm = LiteSVM::new();
    svm.add_program(solana_bounty_escrow::id(), PROGRAM_BYTES)
        .unwrap();
    svm
}

fn derive_bounty_pda(sponsor: &Pubkey, bounty_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[BOUNTY_SEED, sponsor.as_ref(), &bounty_id.to_le_bytes()],
        &solana_bounty_escrow::id(),
    )
    .0
}

fn derive_vault_pda(bounty: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(
        &[VAULT_SEED, bounty.as_ref()],
        &solana_bounty_escrow::id(),
    )
    .0
}

fn send_ix(
    svm: &mut LiteSVM,
    ix: Instruction,
    payer: &Keypair,
    signers: &[&Keypair],
) -> Result<litesvm::types::TransactionMetadata, litesvm::types::FailedTransactionMetadata> {
    let blockhash = svm.latest_blockhash();
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &blockhash);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
    svm.send_transaction(tx)
}

#[test]
fn test_bounty_happy_path_and_balances() {
    let mut svm = setup_svm();
    let program_id = solana_bounty_escrow::id();

    let sponsor = Keypair::new();
    let builder = Keypair::new();
    svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
    svm.airdrop(&builder.pubkey(), 1_000_000_000).unwrap();

    let bounty_id: u64 = 1;
    let reward_lamports: u64 = 2_000_000_000;
    let title = "Build Solana Indexer".to_string();
    let submission_url = "https://github.com/example/solana-indexer".to_string();

    let bounty = derive_bounty_pda(&sponsor.pubkey(), bounty_id);
    let vault = derive_vault_pda(&bounty);

    // 1. create_bounty
    let create_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CreateBounty {
            bounty_id,
            title: title.clone(),
            reward_lamports,
        }
        .data(),
        solana_bounty_escrow::accounts::CreateBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let res = send_ix(&mut svm, create_ix, &sponsor, &[&sponsor]);
    assert!(res.is_ok(), "create_bounty failed: {:?}", res.err());

    assert_eq!(svm.get_account(&vault).unwrap().lamports, reward_lamports);
    let bounty_acc = svm.get_account(&bounty).unwrap();
    let mut data: &[u8] = &bounty_acc.data;
    let state = BountyAccount::try_deserialize(&mut data).unwrap();
    assert_eq!(state.sponsor, sponsor.pubkey());
    assert_eq!(state.bounty_id, bounty_id);
    assert_eq!(state.title, title);
    assert_eq!(state.reward_lamports, reward_lamports);
    assert_eq!(state.status, BountyStatus::Open);
    assert_eq!(state.builder, None);

    // 2. submit_work
    let submit_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::SubmitWork {
            submission_url: submission_url.clone(),
        }
        .data(),
        solana_bounty_escrow::accounts::SubmitWork {
            builder: builder.pubkey(),
            bounty,
        }
        .to_account_metas(None),
    );
    let res = send_ix(&mut svm, submit_ix, &builder, &[&builder]);
    assert!(res.is_ok(), "submit_work failed: {:?}", res.err());

    let bounty_acc = svm.get_account(&bounty).unwrap();
    let mut data: &[u8] = &bounty_acc.data;
    let state = BountyAccount::try_deserialize(&mut data).unwrap();
    assert_eq!(state.status, BountyStatus::Submitted);
    assert_eq!(state.builder, Some(builder.pubkey()));
    assert_eq!(state.submission_url, submission_url);

    // 3. approve_and_payout
    let builder_balance_before = svm.get_account(&builder.pubkey()).unwrap().lamports;
    let payout_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::ApproveAndPayout {}.data(),
        solana_bounty_escrow::accounts::ApproveAndPayout {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            builder: builder.pubkey(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let res = send_ix(&mut svm, payout_ix, &sponsor, &[&sponsor]);
    assert!(res.is_ok(), "approve_and_payout failed: {:?}", res.err());

    let builder_balance_after = svm.get_account(&builder.pubkey()).unwrap().lamports;
    assert_eq!(
        builder_balance_after - builder_balance_before,
        reward_lamports
    );
    let vault_after = svm.get_account(&vault).map(|a| a.lamports).unwrap_or(0);
    assert_eq!(vault_after, 0);

    let bounty_acc = svm.get_account(&bounty).unwrap();
    let mut data: &[u8] = &bounty_acc.data;
    let state = BountyAccount::try_deserialize(&mut data).unwrap();
    assert_eq!(state.status, BountyStatus::Completed);
}

#[test]
fn test_cancel_bounty_refund() {
    let mut svm = setup_svm();
    let program_id = solana_bounty_escrow::id();

    let sponsor = Keypair::new();
    svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();

    let bounty_id: u64 = 42;
    let reward_lamports: u64 = 1_500_000_000;
    let bounty = derive_bounty_pda(&sponsor.pubkey(), bounty_id);
    let vault = derive_vault_pda(&bounty);

    let create_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CreateBounty {
            bounty_id,
            title: "Cancelable Bounty".to_string(),
            reward_lamports,
        }
        .data(),
        solana_bounty_escrow::accounts::CreateBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    send_ix(&mut svm, create_ix, &sponsor, &[&sponsor]).unwrap();

    let sponsor_before_cancel = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
    let bounty_rent = svm.get_account(&bounty).unwrap().lamports;

    let cancel_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CancelBounty {}.data(),
        solana_bounty_escrow::accounts::CancelBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let res = send_ix(&mut svm, cancel_ix, &sponsor, &[&sponsor]);
    assert!(res.is_ok(), "cancel_bounty failed: {:?}", res.err());

    let sponsor_after_cancel = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
    // Sponsor receives reward_lamports + bounty_rent minus 5000 lamports tx fee
    assert_eq!(
        sponsor_after_cancel + 5_000 - sponsor_before_cancel,
        reward_lamports + bounty_rent
    );
    let vault_after = svm.get_account(&vault).map(|a| a.lamports).unwrap_or(0);
    assert_eq!(vault_after, 0);
    let bounty_after = svm.get_account(&bounty).map(|a| a.lamports).unwrap_or(0);
    assert_eq!(bounty_after, 0);
}

#[test]
fn test_unauthorized_and_invalid_state_transitions() {
    let mut svm = setup_svm();
    let program_id = solana_bounty_escrow::id();

    let sponsor = Keypair::new();
    let builder = Keypair::new();
    let attacker = Keypair::new();
    svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
    svm.airdrop(&builder.pubkey(), 1_000_000_000).unwrap();
    svm.airdrop(&attacker.pubkey(), 1_000_000_000).unwrap();

    let bounty_id: u64 = 99;
    let reward_lamports: u64 = 1_000_000_000;
    let bounty = derive_bounty_pda(&sponsor.pubkey(), bounty_id);
    let vault = derive_vault_pda(&bounty);

    // Zero reward should fail
    let bad_create_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CreateBounty {
            bounty_id,
            title: "Valid Title".to_string(),
            reward_lamports: 0,
        }
        .data(),
        solana_bounty_escrow::accounts::CreateBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send_ix(&mut svm, bad_create_ix, &sponsor, &[&sponsor]).is_err());

    // Create valid bounty
    let create_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CreateBounty {
            bounty_id,
            title: "Valid Title".to_string(),
            reward_lamports,
        }
        .data(),
        solana_bounty_escrow::accounts::CreateBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    send_ix(&mut svm, create_ix, &sponsor, &[&sponsor]).unwrap();

    // Payout while Open should fail
    let early_payout_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::ApproveAndPayout {}.data(),
        solana_bounty_escrow::accounts::ApproveAndPayout {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            builder: builder.pubkey(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send_ix(&mut svm, early_payout_ix, &sponsor, &[&sponsor]).is_err());

    // Submit work
    let submit_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::SubmitWork {
            submission_url: "https://github.com/example/pr/1".to_string(),
        }
        .data(),
        solana_bounty_escrow::accounts::SubmitWork {
            builder: builder.pubkey(),
            bounty,
        }
        .to_account_metas(None),
    );
    send_ix(&mut svm, submit_ix, &builder, &[&builder]).unwrap();

    // Cancel while Submitted should fail
    let cancel_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::CancelBounty {}.data(),
        solana_bounty_escrow::accounts::CancelBounty {
            sponsor: sponsor.pubkey(),
            bounty,
            vault,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send_ix(&mut svm, cancel_ix, &sponsor, &[&sponsor]).is_err());

    // Unauthorized payout by attacker should fail
    let unauth_payout_ix = Instruction::new_with_bytes(
        program_id,
        &solana_bounty_escrow::instruction::ApproveAndPayout {}.data(),
        solana_bounty_escrow::accounts::ApproveAndPayout {
            sponsor: attacker.pubkey(),
            bounty,
            vault,
            builder: builder.pubkey(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send_ix(&mut svm, unauth_payout_ix, &attacker, &[&attacker]).is_err());
}
