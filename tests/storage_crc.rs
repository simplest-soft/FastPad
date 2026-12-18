//! The CRC-32 tables (slicing-by-8) are built by the compiler; build them again at run time
//! to check them.

#[test]
fn crc_tables_match_a_run_time_build() {
    let t = std::hint::black_box(lightpad::storage::make_crc_tables)();
    assert_eq!(t, lightpad::storage::CRC_TABLE);
}
