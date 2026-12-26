//! Document IDs: 16 bytes in base58check, as automerge-repo wrote them, so IDs from before protocol 3 stay the same.

use sha2::{Digest, Sha256};

const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

pub fn document_id(bytes: [u8; 16]) -> String {
    let sum = Sha256::digest(Sha256::digest(bytes));
    let all = [&bytes[..], &sum[..4]].concat();
    // Base 58 digits, the last first: each byte multiplies what's there by 256.
    let mut digits: Vec<u32> = Vec::new();
    for byte in &all {
        let mut carry = u32::from(*byte);
        for digit in digits.iter_mut() {
            carry += *digit << 8;
            *digit = carry % 58;
            carry /= 58;
        }
        while carry > 0 { digits.push(carry % 58); carry /= 58; }
    }
    let zeros = all.iter().take_while(|b| **b == 0).count();
    std::iter::repeat_n(0, zeros).chain(digits.into_iter().rev()).map(|d| ALPHABET[d as usize] as char).collect()
}

/// A note's shared document's ID: its UUID's 16 bytes. None if it isn't a UUID.
pub fn of_note(uuid: &str) -> Option<String> {
    let groups: Vec<_> = uuid.split('-').collect();
    if groups.iter().map(|g| g.len()).ne([8, 4, 4, 4, 12]) || !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_hexdigit())) { return None; }
    Some(document_id(u128::from_str_radix(&groups.concat(), 16).ok()?.to_be_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_have_the_ids_automerge_repo_gave_them() {
        assert_eq!(of_note("D54A8FCB-E1FB-4B3C-BE0C-BE7BE8B7A8A0").unwrap(), "3yM9RNcJ79eJriz43K3d9BWUwCFJ");
        assert_eq!(of_note("00000000-0000-4000-8000-000000000004").unwrap(), "111111QXhYZza3GqLStkBdPno");
        for not in ["", "D54A8FCB", "D54A8FCB-E1FB-4B3C-BE0C-BE7BE8B7A8AG", "D54A8FCBE1FB-4B3C-BE0C-BE7B-E8B7A8A0", "é54A8FC-E1FB-4B3C-BE0C-BE7BE8B7A8A0"] {
            assert_eq!(of_note(not), None, "{not}");
        }
    }
}
