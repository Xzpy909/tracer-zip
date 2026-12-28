//! The entries of Tracer Zip in the menu that the Windows Explorer shows for files.
//!
//! The Explorer loads this library, so it does as little as possible: it only looks at what is
//! selected, and starts `tracer-zip.exe` next to it for everything else. The installer registers it.

mod entries;
#[path = "../../src/names.rs"]
mod names;
#[cfg(windows)]
mod shell;

/// What Windows knows this library by. The installer has it too.
pub const ID: u128 = 0x6b1f0c52_8e0d_4c7e_9a35_d2f47c10b8e4;

#[cfg(test)]
mod tests {
    #[test]
    fn the_installer_has_the_same_id() {
        let id = format!("{:032X}", super::ID);
        let parts = [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]];
        let installer = include_str!("../../packaging/windows/tracer-zip.nsi");
        assert!(installer.contains(&format!("{{{}}}", parts.join("-"))));
    }
}
