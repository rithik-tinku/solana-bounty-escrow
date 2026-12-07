use anchor_lang::prelude::*;

#[error_code]
pub enum BountyError {
    #[msg("Title must be between 1 and 64 bytes.")]
    InvalidTitleLength,
    #[msg("Submission URL must be between 1 and 200 bytes.")]
    InvalidUrlLength,
    #[msg("Reward lamports must be greater than zero.")]
    InsufficientReward,
    #[msg("Invalid bounty status for this operation.")]
    InvalidStatus,
    #[msg("Builder account does not match the submitted builder.")]
    InvalidBuilder,
}
