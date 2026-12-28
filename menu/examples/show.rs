//! Shows what the menu of the Explorer has for a file, and can choose an entry. The workflow
//! "Package" tries the installed menu with it.
//!
//!   show FILE [TEXT]

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IDataObject,
    };
    use windows::Win32::UI::Shell::{
        BHID_DataObject, BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu,
        IShellExtInit, IShellItem, SHCreateItemFromParsingName,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSubMenu, HMENU,
        MF_BYPOSITION, SW_SHOWNORMAL,
    };
    use windows::core::{GUID, HSTRING, Interface, PCSTR};

    /// Everything in a menu, with the numbers for choosing it.
    fn list(menu: HMENU, depth: usize, found: &mut Vec<(usize, String, u32)>) {
        // SAFETY: the menu is there, and the text has a length.
        unsafe {
            for at in 0..GetMenuItemCount(Some(menu)) {
                let mut text = [0; 260];
                let len = GetMenuStringW(menu, at as u32, Some(&mut text), MF_BYPOSITION);
                let text = String::from_utf16_lossy(&text[..len as usize]);
                found.push((depth, text, GetMenuItemID(menu, at)));
                let inner = GetSubMenu(menu, at);
                if !inner.is_invalid() {
                    list(inner, depth + 1, found);
                }
            }
        }
    }

    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().expect("a file");
    let wanted = arguments.next();
    // SAFETY: all of these get valid values, in one thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None)?;
        let handler: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
        let menu = CreatePopupMenu()?;
        handler
            .QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL)
            .ok()?;
        let mut found = Vec::new();
        list(menu, 0, &mut found);
        // Only our own entries are of interest.
        let Some(start) = found.iter().position(|(_, text, _)| text == "Tracer Zip") else {
            for (_, text, _) in found.iter().filter(|(depth, ..)| *depth == 0) {
                println!("{text}");
            }
            let id = GUID::from_u128(0x6b1f0c52_8e0d_4c7e_9a35_d2f47c10b8e4);
            println!("Tracer Zip is not in the menu. Without the Explorer:");
            let own: IShellExtInit = CoCreateInstance(&id, None, CLSCTX_INPROC_SERVER)?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            println!("Initialize: {:?}", own.Initialize(None, &data, None));
            let menu = CreatePopupMenu()?;
            let own: IContextMenu = own.cast()?;
            let added = own.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL);
            println!("QueryContextMenu: {added:?}");
            std::process::exit(1);
        };
        let own: Vec<_> = found[start + 1..].iter().take_while(|e| e.0 > 0).collect();
        for (depth, text, _) in &own {
            println!("{}{}", "  ".repeat(*depth), text.replace('\t', " | "));
        }
        if let Some(wanted) = wanted {
            let entry = own.iter().find(|e| e.1.starts_with(&wanted));
            let number = entry.expect("this entry is not in the menu").2 - 1;
            handler.InvokeCommand(&CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                lpVerb: PCSTR(number as usize as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            })?;
            // The paths are sent in a thread of this program.
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    println!("This is for Windows.");
}
