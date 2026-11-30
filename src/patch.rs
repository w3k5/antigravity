const ORIGINAL: &[u8] = b"ineligible";
const PATCHED: &[u8] = b"inexigible";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchState {
    Unpatched,
    Patched,
    Mixed,
    Unknown,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn inspect_bytes(data: &[u8]) -> PatchState {
    match (find(data, ORIGINAL).is_some(), find(data, PATCHED).is_some()) {
        (true, false) => PatchState::Unpatched,
        (false, true) => PatchState::Patched,
        (true, true) => PatchState::Mixed,
        (false, false) => PatchState::Unknown,
    }
}

pub fn make_patched(data: &[u8]) -> Result<Vec<u8>, String> {
    if inspect_bytes(data) != PatchState::Unpatched {
        return Err("файл не находится в поддерживаемом непропатченном состоянии".into());
    }

    let mut output = Vec::with_capacity(data.len());
    let mut remaining = data;
    while let Some(position) = find(remaining, ORIGINAL) {
        output.extend_from_slice(&remaining[..position]);
        output.extend_from_slice(PATCHED);
        remaining = &remaining[position + ORIGINAL.len()..];
    }
    output.extend_from_slice(remaining);

    if output.len() != data.len() || inspect_bytes(&output) != PatchState::Patched {
        return Err("проверка патченного содержимого не прошла".into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_four_states() {
        assert_eq!(inspect_bytes(b"prefix ineligible suffix"), PatchState::Unpatched);
        assert_eq!(inspect_bytes(b"prefix inexigible suffix"), PatchState::Patched);
        assert_eq!(
            inspect_bytes(b"ineligible and inexigible"),
            PatchState::Mixed
        );
        assert_eq!(inspect_bytes(b"unrelated bytes"), PatchState::Unknown);
    }

    #[test]
    fn replaces_every_occurrence_and_preserves_length() {
        let original = b"ineligible\0ineligible\0tail";
        let patched = make_patched(original).expect("supported input must patch");

        assert_eq!(patched, b"inexigible\0inexigible\0tail");
        assert_eq!(patched.len(), original.len());
    }

    #[test]
    fn covers_ineligible_tiers() {
        let patched = make_patched(b"ineligible_tiers").expect("supported input must patch");
        assert_eq!(patched, b"inexigible_tiers");
    }

    #[test]
    fn rejects_mixed_and_unknown_without_output() {
        assert!(make_patched(b"ineligible inexigible").is_err());
        assert!(make_patched(b"unrelated bytes").is_err());
    }
}
