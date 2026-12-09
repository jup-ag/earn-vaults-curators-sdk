use {
    crate::{check_account_layout, constants::MAX_ENTRY_FEE_BPS, state::Account},
    codama_macros::CodamaAccount,
    solana_address::Address,
    solana_program_error::ProgramError,
    wincode::{SchemaRead, SchemaWrite, ZeroCopy},
    zeropod::{I64, U64},
};

pub const FULFILLED_PENDING: u8 = 0;
pub const FULFILLED_DONE: u8 = 1;
pub const FULFILLED_PARTIAL: u8 = 2;

/// Pre-upgrade header, retained for transfer-hook compatibility.
#[derive(SchemaRead, SchemaWrite)]
#[wincode(assert_zero_copy)]
#[repr(C)]
pub struct LegacyEscrow {
    pub amount: U64,
    pub created_at: I64,
    pub owner: Address,
    pub vault: Address,
    pub request_type: u8,
    pub fulfilled: u8,
    pub bump: u8,
    pub ta_bump: u8,
    pub share_ta_bump: u8,
    pub unlock_at: I64,
    pub nonce: U64,
}

impl Account for LegacyEscrow {
    const LEN: usize = 1 + core::mem::size_of::<Self>();
    const DISCRIMINATOR: u8 = 3;
}
check_account_layout!(LegacyEscrow);

#[derive(SchemaRead, SchemaWrite, CodamaAccount)]
#[codama(discriminator(bytes = [3]))]
#[wincode(assert_zero_copy)]
#[repr(C)]
pub struct Escrow {
    #[codama(type = number(u64))]
    pub amount: U64,
    #[codama(type = number(i64))]
    pub created_at: I64,
    pub owner: Address,
    pub vault: Address,
    pub request_type: u8,
    pub fulfilled: u8,
    pub bump: u8,
    pub ta_bump: u8,
    pub share_ta_bump: u8,
    #[codama(type = number(i64))]
    pub unlock_at: I64,
    #[codama(type = number(u64))]
    pub nonce: U64,
    /// Minimum shares for a deposit; minimum tokens for the original redeem.
    #[codama(type = number(u64))]
    pub min_out: U64,
    /// Fixed denominator for redeem partial fills; entry-fee cap (bps) for queued subscribes.
    #[codama(type = number(u64))]
    pub original_shares: U64,
    /// User-selected redemption token; zero for deposits and migrated requests.
    pub payout_mint: Address,
}

impl Account for Escrow {
    const LEN: usize = 1 + core::mem::size_of::<Self>();
    const DISCRIMINATOR: u8 = 3;
}

check_account_layout!(Escrow);

impl Escrow {
    /// Store the entry-fee cap (bps) for a queued subscribe in `original_shares`.
    #[inline]
    pub fn set_subscribe_fee_cap(&mut self, fee_bps: u16) {
        self.original_shares = U64::from(u64::from(fee_bps.min(MAX_ENTRY_FEE_BPS)));
    }

    /// Entry-fee cap (bps) pinned at enqueue (0 for pre-upgrade or out-of-range escrows).
    #[inline]
    pub fn subscribe_fee_cap_bps(&self) -> u16 {
        u16::try_from(self.original_shares.get())
            .unwrap_or(0)
            .min(MAX_ENTRY_FEE_BPS)
    }

    /// Read either complete layout without accepting a truncated protection tail.
    pub fn read_header(data: &[u8]) -> Result<&LegacyEscrow, ProgramError> {
        if data.first() != Some(&Self::DISCRIMINATOR)
            || (data.len() != LegacyEscrow::LEN && data.len() != Self::LEN)
        {
            return Err(ProgramError::InvalidAccountData);
        }
        LegacyEscrow::from_bytes(&data[1..LegacyEscrow::LEN])
            .map_err(|_| ProgramError::InvalidAccountData)
    }
}

const _: () =
    assert!(core::mem::offset_of!(Escrow, min_out) == core::mem::size_of::<LegacyEscrow>());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escrow_layout_rejects_truncated_limits() {
        assert_eq!(LegacyEscrow::LEN, 102);
        assert_eq!(Escrow::LEN, 150);
        let mut data = [0; Escrow::LEN + 1];
        data[0] = Escrow::DISCRIMINATOR;
        for len in 0..=data.len() {
            assert_eq!(
                <Escrow as Account>::read(&data[..len]).is_ok(),
                len == Escrow::LEN
            );
            assert_eq!(
                Escrow::read_header(&data[..len]).is_ok(),
                len == LegacyEscrow::LEN || len == Escrow::LEN
            );
        }
        data[0] = 5;
        assert!(Escrow::read_header(&data[..Escrow::LEN]).is_err());
    }

    #[test]
    fn subscribe_fee_cap_fails_closed_on_out_of_range() {
        let mut escrow: Escrow = unsafe { core::mem::zeroed() };
        assert_eq!(escrow.subscribe_fee_cap_bps(), 0);
        escrow.set_subscribe_fee_cap(250);
        assert_eq!(escrow.subscribe_fee_cap_bps(), 250);
        escrow.original_shares = U64::from(u64::from(u16::MAX) + 1);
        assert_eq!(escrow.subscribe_fee_cap_bps(), 0);
        escrow.original_shares = U64::from(u64::MAX);
        assert_eq!(escrow.subscribe_fee_cap_bps(), 0);
    }
}
