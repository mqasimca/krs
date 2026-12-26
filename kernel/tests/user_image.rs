//! U1-LOAD. These ELF bytes are data only and are never executed.
use krs_kernel::process::image::{Error::*, validate};

const TEXT: u64 = 0x400000;
const DATA: usize = 64 + 56;

fn put<const N: usize>(image: &mut [u8], offset: usize, bytes: [u8; N]) {
    image[offset..offset + N].copy_from_slice(&bytes);
}

fn fixture() -> Vec<u8> {
    let mut bytes = vec![0; 8192];
    put(&mut bytes, 0, *b"\x7fELF\x02\x01\x01");
    put(&mut bytes, 16, 2u16.to_le_bytes());
    put(&mut bytes, 18, 62u16.to_le_bytes());
    put(&mut bytes, 20, 1u32.to_le_bytes());
    put(&mut bytes, 24, TEXT.to_le_bytes());
    put(&mut bytes, 32, 64u64.to_le_bytes());
    put(&mut bytes, 52, 64u16.to_le_bytes());
    put(&mut bytes, 54, 56u16.to_le_bytes());
    put(&mut bytes, 56, 2u16.to_le_bytes());
    for (at, flags, offset) in [(64, 5u32, 0u64), (DATA, 6, 4096)] {
        put(&mut bytes, at, 1u32.to_le_bytes());
        put(&mut bytes, at + 4, flags.to_le_bytes());
        put(&mut bytes, at + 8, offset.to_le_bytes());
        put(&mut bytes, at + 16, (TEXT + offset).to_le_bytes());
        put(&mut bytes, at + 32, 512u64.to_le_bytes());
        put(&mut bytes, at + 40, 1024u64.to_le_bytes());
        put(&mut bytes, at + 48, 4096u64.to_le_bytes());
    }
    bytes
}

#[test]
fn byte_disjoint_segments_must_not_share_a_page() {
    let mut bytes = fixture();
    assert_eq!(validate(&bytes), Ok(TEXT));
    // Text ends at byte 1024. Starting writable data there shares the RX page.
    put(&mut bytes, DATA + 8, 1024u64.to_le_bytes());
    put(&mut bytes, DATA + 16, (TEXT + 1024).to_le_bytes());
    assert_eq!(validate(&bytes), Err(PageOverlap));
}

#[test]
fn require_static_little_endian_x86_64_and_complete_headers() {
    let mut bytes = fixture();
    for end in 0..176 {
        assert!(validate(&bytes[..end]).is_err());
    }
    for index in [0, 4, 5, 6, 16, 18, 20, 52, 54] {
        bytes[index] ^= 1;
        assert_eq!(validate(&bytes), Err(Header));
        bytes[index] ^= 1;
    }
    for offset in [0, 63, 8192, u64::MAX] {
        put(&mut bytes, 32, offset.to_le_bytes());
        assert_eq!(validate(&bytes), Err(Table));
    }
    for count in [0u16, 17, u16::MAX] {
        let mut bad = fixture();
        put(&mut bad, 56, count.to_le_bytes());
        assert_eq!(validate(&bad), Err(Table));
    }
}

#[test]
fn exact_table_limit_and_last_segment_are_checked() {
    let mut bytes = fixture();
    put(&mut bytes, 56, 16u16.to_le_bytes());
    for i in 2..16 {
        let at = 64 + 56 * i;
        put(&mut bytes, at, 1u32.to_le_bytes());
        put(&mut bytes, at + 4, 4u32.to_le_bytes());
        put(&mut bytes, at + 16, (TEXT + i as u64 * 4096).to_le_bytes());
        put(&mut bytes, at + 40, 4096u64.to_le_bytes());
    }
    assert_eq!(validate(&bytes), Ok(TEXT));
    put(&mut bytes, 64 + 56 * 15 + 4, 7u32.to_le_bytes());
    assert_eq!(validate(&bytes), Err(Permissions));
}

#[test]
fn reject_dynamic_loading_and_executable_stack() {
    let mut bytes = fixture();
    for kind in [2u32, 3, 0xffff_ffff] {
        put(&mut bytes, DATA, kind.to_le_bytes());
        assert_eq!(validate(&bytes), Err(Unsupported));
    }
    put(&mut bytes, DATA, 0x6474_e551u32.to_le_bytes());
    assert_eq!(validate(&bytes), Ok(TEXT));
    put(&mut bytes, DATA + 4, 7u32.to_le_bytes());
    assert_eq!(validate(&bytes), Err(Unsupported));
    put(&mut bytes, DATA + 4, 6u32.to_le_bytes());
    put(&mut bytes, 64, 0x6474_e551u32.to_le_bytes());
    put(&mut bytes, 68, 6u32.to_le_bytes());
    assert_eq!(validate(&bytes), Err(Unsupported));
    put(&mut bytes, 56, 1u16.to_le_bytes());
    assert_eq!(validate(&bytes), Err(Entry));
}

#[test]
fn entry_must_be_in_executable_file_bytes() {
    let mut bytes = fixture();
    put(&mut bytes, 24, (TEXT + 511).to_le_bytes());
    assert_eq!(validate(&bytes), Ok(TEXT + 511));
    for address in [TEXT - 1, TEXT + 512, TEXT + 4096, u64::MAX] {
        put(&mut bytes, 24, address.to_le_bytes());
        assert_eq!(validate(&bytes), Err(Entry));
    }
}

#[test]
fn reject_bad_permissions_sizes_and_file_offsets() {
    for flags in [0u32, 1, 2, 3, 7, 0x8000_0005] {
        let mut bytes = fixture();
        put(&mut bytes, 68, flags.to_le_bytes());
        assert_eq!(validate(&bytes), Err(Permissions));
    }
    for (at, value, error) in [
        (40, 0u64, Size),
        (32, 1025, Size),
        (8, 8192 - 511, FileRange),
        (8, u64::MAX, FileRange),
    ] {
        let mut bytes = fixture();
        put(&mut bytes, DATA + at, value.to_le_bytes());
        assert_eq!(validate(&bytes), Err(error));
    }
    let mut bytes = fixture();
    assert_eq!(validate(&bytes[..4608]), Ok(TEXT));
    assert_eq!(validate(&bytes[..4607]), Err(FileRange));
    put(&mut bytes, DATA + 32, 0u64.to_le_bytes());
    assert_eq!(validate(&bytes[..4096]), Ok(TEXT));
}

#[test]
fn reserve_low_addresses_stack_guard_and_kernel_space() {
    let mut bytes = fixture();
    for base in [
        0x7ffe_f000,
        0x7fff_0000,
        0x8000_0000,
        0xffff_ffff_8000_0000,
        u64::MAX,
    ] {
        put(&mut bytes, DATA + 16, base.to_le_bytes());
        assert_eq!(validate(&bytes), Err(UserRange));
    }
    put(&mut bytes, DATA + 16, 0x7ffe_e000u64.to_le_bytes());
    put(&mut bytes, DATA + 40, 4096u64.to_le_bytes());
    assert_eq!(validate(&bytes), Ok(TEXT));
    put(&mut bytes, DATA + 40, 4097u64.to_le_bytes());
    assert_eq!(validate(&bytes), Err(UserRange));
    for base in [0u64, 0xf000, 0x10000] {
        let mut bytes = fixture();
        put(&mut bytes, 64 + 16, base.to_le_bytes());
        put(&mut bytes, 24, base.to_le_bytes());
        assert_eq!(
            validate(&bytes),
            if base == 0x10000 {
                Ok(base)
            } else {
                Err(UserRange)
            }
        );
    }
}

#[test]
fn enforce_page_congruence_and_stronger_alignment() {
    for alignment in [0u64, 1, 4096, 8192] {
        let mut bytes = fixture();
        put(&mut bytes, DATA + 48, alignment.to_le_bytes());
        assert_eq!(validate(&bytes), Ok(TEXT));
        put(&mut bytes, DATA + 16, (TEXT + 4097).to_le_bytes());
        assert_eq!(validate(&bytes), Err(Alignment));
    }
    let mut bytes = fixture();
    put(&mut bytes, DATA + 48, 3u64.to_le_bytes());
    assert_eq!(validate(&bytes), Err(Alignment));
    put(&mut bytes, DATA + 48, 8192u64.to_le_bytes());
    put(&mut bytes, DATA + 16, (TEXT + 8192).to_le_bytes());
    assert_eq!(validate(&bytes), Err(Alignment));
}

#[test]
fn fixed_loader_copies_only_the_first_file_backed_page() {
    use krs_kernel::process::image::fixed_text;
    let mut image = fixture();
    assert_eq!(fixed_text(&[]), Err(Header));
    assert_eq!(fixed_text(&image), Err(Unsupported));
    put(&mut image, 56, 1u16.to_le_bytes());
    put(&mut image, 96, 511u64.to_le_bytes());
    image[510..].fill(0xff);
    let mut page = [u64::MAX; 512];
    let (entry, text) = fixed_text(&image).unwrap();
    assert_eq!(entry, TEXT);
    text.copy_into(&mut page);
    let copied: Vec<_> = page.into_iter().flat_map(u64::to_le_bytes).collect();
    assert_eq!(copied[..511], image[..511]);
    assert!(copied[511..].iter().all(|&b| b == 0));
    for changes in [
        vec![(32, 128)],
        vec![(72, 4096)],
        vec![(80, TEXT + 4096), (24, TEXT + 4096)],
        vec![(104, 4097)],
    ] {
        let mut bad = image.clone();
        bad.copy_within(64..120, 128);
        for (at, value) in changes {
            put(&mut bad, at, value.to_le_bytes());
        }
        assert_eq!(fixed_text(&bad), Err(Unsupported));
    }
}
