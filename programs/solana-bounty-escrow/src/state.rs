use anchor_lang::prelude::*;

use crate::constants::{MAX_TITLE_LEN, MAX_URL_LEN};

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum BountyStatus {
    Open,
    Submitted,
    Completed,
}

#[account]
#[derive(InitSpace)]
pub struct BountyAccount {
    pub sponsor: Pubkey,
    pub bounty_id: u64,
    #[max_len(MAX_TITLE_LEN)]
    pub title: String,
    pub reward_lamports: u64,
    pub status: BountyStatus,
    pub builder: Option<Pubkey>,
    #[max_len(MAX_URL_LEN)]
    pub submission_url: String,
    pub bump: u8,
    pub vault_bump: u8,
}
