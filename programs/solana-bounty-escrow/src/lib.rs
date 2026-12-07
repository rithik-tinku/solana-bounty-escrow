pub mod constants;
pub mod error;
pub mod state;

use anchor_lang::prelude::*;
use anchor_lang::system_program::{self, Transfer};

pub use constants::*;
pub use error::BountyError;
pub use state::*;

declare_id!("E3Ahwwp1HuMZgFmgZHBT75kzfeKqD35E65VqpAmTmbnw");

#[program]
pub mod solana_bounty_escrow {
    use super::*;

    /// Initializes a new bounty PDA and escrows `reward_lamports` of SOL into the vault PDA.
    pub fn create_bounty(
        ctx: Context<CreateBounty>,
        bounty_id: u64,
        title: String,
        reward_lamports: u64,
    ) -> Result<()> {
        require!(
            !title.is_empty() && title.len() <= MAX_TITLE_LEN,
            BountyError::InvalidTitleLength
        );
        require!(reward_lamports > 0, BountyError::InsufficientReward);

        let bounty = &mut ctx.accounts.bounty;
        bounty.sponsor = ctx.accounts.sponsor.key();
        bounty.bounty_id = bounty_id;
        bounty.title = title.clone();
        bounty.reward_lamports = reward_lamports;
        bounty.status = BountyStatus::Open;
        bounty.builder = None;
        bounty.submission_url = String::new();
        bounty.bump = ctx.bumps.bounty;
        bounty.vault_bump = ctx.bumps.vault;

        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.key(),
            Transfer {
                from: ctx.accounts.sponsor.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
            },
        );
        system_program::transfer(cpi_ctx, reward_lamports)?;

        emit!(BountyCreated {
            bounty: bounty.key(),
            sponsor: bounty.sponsor,
            bounty_id,
            title,
            reward_lamports,
        });

        Ok(())
    }

    /// Allows a builder to submit work (GitHub/demo URL) while the bounty is Open.
    pub fn submit_work(ctx: Context<SubmitWork>, submission_url: String) -> Result<()> {
        require!(
            !submission_url.is_empty() && submission_url.len() <= MAX_URL_LEN,
            BountyError::InvalidUrlLength
        );

        let bounty = &mut ctx.accounts.bounty;
        require!(
            bounty.status == BountyStatus::Open,
            BountyError::InvalidStatus
        );

        bounty.status = BountyStatus::Submitted;
        bounty.builder = Some(ctx.accounts.builder.key());
        bounty.submission_url = submission_url.clone();

        emit!(WorkSubmitted {
            bounty: bounty.key(),
            builder: ctx.accounts.builder.key(),
            submission_url,
        });

        Ok(())
    }

    /// Approves the submitted work and transfers all escrowed SOL from the vault PDA to the builder.
    pub fn approve_and_payout(ctx: Context<ApproveAndPayout>) -> Result<()> {
        let bounty = &mut ctx.accounts.bounty;
        require!(
            bounty.status == BountyStatus::Submitted,
            BountyError::InvalidStatus
        );
        require!(
            bounty.builder == Some(ctx.accounts.builder.key()),
            BountyError::InvalidBuilder
        );

        let vault_balance = ctx.accounts.vault.lamports();
        let bounty_key = bounty.key();
        let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, bounty_key.as_ref(), &[bounty.vault_bump]]];

        let cpi_ctx = CpiContext::new_with_signer(
            ctx.accounts.system_program.key(),
            Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.builder.to_account_info(),
            },
            signer_seeds,
        );
        system_program::transfer(cpi_ctx, vault_balance)?;

        bounty.status = BountyStatus::Completed;

        emit!(BountyPaid {
            bounty: bounty.key(),
            sponsor: bounty.sponsor,
            builder: ctx.accounts.builder.key(),
            reward_lamports: vault_balance,
        });

        Ok(())
    }

    /// Cancels an Open bounty, refunds escrowed SOL to the sponsor, and closes the bounty account.
    pub fn cancel_bounty(ctx: Context<CancelBounty>) -> Result<()> {
        let bounty = &ctx.accounts.bounty;
        require!(
            bounty.status == BountyStatus::Open,
            BountyError::InvalidStatus
        );

        let vault_balance = ctx.accounts.vault.lamports();
        if vault_balance > 0 {
            let bounty_key = bounty.key();
            let signer_seeds: &[&[&[u8]]] =
                &[&[VAULT_SEED, bounty_key.as_ref(), &[bounty.vault_bump]]];

            let cpi_ctx = CpiContext::new_with_signer(
                ctx.accounts.system_program.key(),
                Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.sponsor.to_account_info(),
                },
                signer_seeds,
            );
            system_program::transfer(cpi_ctx, vault_balance)?;
        }

        Ok(())
    }
}

#[derive(Accounts)]
#[instruction(bounty_id: u64)]
pub struct CreateBounty<'info> {
    #[account(mut)]
    pub sponsor: Signer<'info>,

    #[account(
        init,
        payer = sponsor,
        space = 8 + BountyAccount::INIT_SPACE,
        seeds = [BOUNTY_SEED, sponsor.key().as_ref(), &bounty_id.to_le_bytes()],
        bump,
    )]
    pub bounty: Account<'info, BountyAccount>,

    /// CHECK: PDA vault holding escrowed SOL for this bounty; verified by seeds.
    #[account(
        mut,
        seeds = [VAULT_SEED, bounty.key().as_ref()],
        bump,
    )]
    pub vault: SystemAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SubmitWork<'info> {
    pub builder: Signer<'info>,

    #[account(
        mut,
        seeds = [BOUNTY_SEED, bounty.sponsor.as_ref(), &bounty.bounty_id.to_le_bytes()],
        bump = bounty.bump,
    )]
    pub bounty: Account<'info, BountyAccount>,
}

#[derive(Accounts)]
pub struct ApproveAndPayout<'info> {
    pub sponsor: Signer<'info>,

    #[account(
        mut,
        has_one = sponsor,
        seeds = [BOUNTY_SEED, sponsor.key().as_ref(), &bounty.bounty_id.to_le_bytes()],
        bump = bounty.bump,
    )]
    pub bounty: Account<'info, BountyAccount>,

    /// CHECK: PDA vault holding escrowed SOL; verified by seeds.
    #[account(
        mut,
        seeds = [VAULT_SEED, bounty.key().as_ref()],
        bump = bounty.vault_bump,
    )]
    pub vault: SystemAccount<'info>,

    /// CHECK: Builder receiving the payout; verified against `bounty.builder` in handler.
    #[account(mut)]
    pub builder: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CancelBounty<'info> {
    #[account(mut)]
    pub sponsor: Signer<'info>,

    #[account(
        mut,
        has_one = sponsor,
        close = sponsor,
        seeds = [BOUNTY_SEED, sponsor.key().as_ref(), &bounty.bounty_id.to_le_bytes()],
        bump = bounty.bump,
    )]
    pub bounty: Account<'info, BountyAccount>,

    /// CHECK: PDA vault holding escrowed SOL; verified by seeds.
    #[account(
        mut,
        seeds = [VAULT_SEED, bounty.key().as_ref()],
        bump = bounty.vault_bump,
    )]
    pub vault: SystemAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[event]
pub struct BountyCreated {
    pub bounty: Pubkey,
    pub sponsor: Pubkey,
    pub bounty_id: u64,
    pub title: String,
    pub reward_lamports: u64,
}

#[event]
pub struct WorkSubmitted {
    pub bounty: Pubkey,
    pub builder: Pubkey,
    pub submission_url: String,
}

#[event]
pub struct BountyPaid {
    pub bounty: Pubkey,
    pub sponsor: Pubkey,
    pub builder: Pubkey,
    pub reward_lamports: u64,
}
