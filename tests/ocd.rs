//! Reading the OCAD format.

#![cfg(feature = "ocd")]

use omap::ocd;

/// A bare 60-byte OCAD file header of `version`, with no index blocks.
fn header(version: u16) -> Vec<u8> {
    let mut bytes = vec![0; 60];
    bytes[0..2].copy_from_slice(&0x0cad_u16.to_le_bytes());
    bytes[4..6].copy_from_slice(&version.to_le_bytes());
    bytes
}

#[test]
fn versions_12_and_2018_are_read() {
    for version in [12, 2018] {
        assert!(
            ocd::read(header(version).as_slice()).is_ok(),
            "version {version}"
        );
    }
}

#[test]
fn other_versions_are_rejected_by_number() {
    for version in [6, 8, 9, 10, 11, 13, 2019, 2020] {
        assert!(
            matches!(
                ocd::read(header(version).as_slice()),
                Err(ocd::Error::UnsupportedVersion(found)) if found == version
            ),
            "version {version}"
        );
    }
}

#[test]
fn course_setting_projects_and_server_files_are_not_maps() {
    for file_type in [1, 8] {
        let mut bytes = header(12);
        bytes[2] = file_type;
        assert!(
            matches!(
                ocd::read(bytes.as_slice()),
                Err(ocd::Error::NotAMap(found)) if found == file_type
            ),
            "file type {file_type}"
        );
    }
}

#[test]
fn a_file_without_the_ocad_mark_is_not_ocad() {
    let mut bytes = header(12);
    bytes[0] = 0;
    assert!(matches!(
        ocd::read(bytes.as_slice()),
        Err(ocd::Error::NotOcad)
    ));
    assert!(matches!(
        ocd::read(b"<?xml version=\"1.0\"?>".as_slice()),
        Err(ocd::Error::NotOcad)
    ));
}
